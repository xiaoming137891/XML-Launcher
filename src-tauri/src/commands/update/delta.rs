//! Versioned, optional sidecar. The ordinary signed manifest is always authoritative.
use super::*;
use ring::signature::{Ed25519KeyPair, KeyPair};
use std::io::BufReader;
const DOMAIN: &[u8] = b"XML:windows-x64:zstd-prefix:1\0";
const INDEX: &str = "XML-delta.json";
const LIMIT: u64 = 64 * 1024 * 1024;
const WINDOW: u32 = 27;
type Assets = Vec<(String, Vec<u8>)>;
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Patch {
    from: String,
    base: String,
    sha256: String,
    pub size: u64,
}
impl Patch {
    fn name(&self, m: &Manifest) -> String {
        format!("XML-{}-to-{}.patch", self.from, m.version)
    }
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Index {
    repository: String,
    version: String,
    target: String,
    patches: Vec<Patch>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    index: Index,
    signature: String,
}
fn message(index: &Index) -> AppResult<Vec<u8>> {
    let mut v = DOMAIN.to_vec();
    serde_json::to_writer(&mut v, index)?;
    Ok(v)
}
fn invalid() -> AppError {
    AppError::api("增量补丁与当前程序不匹配")
}
fn hash(data: &[u8]) -> String {
    hex(digest::digest(&digest::SHA256, data))
}
fn parse(raw: &[u8], m: &Manifest, public: &[u8]) -> AppResult<Index> {
    if raw.len() > MAX_MANIFEST {
        return Err(invalid());
    }
    let Envelope { index, signature } = serde_json::from_slice(raw)?;
    verify(
        public,
        &message(&index)?,
        &STANDARD.decode(signature).map_err(|_| invalid())?,
    )?;
    let valid = |s: &str| s.len() == 64 && s.bytes().all(|c| c.is_ascii_hexdigit());
    if index.repository != m.repository
        || index.version != m.version
        || index.target != m.sha256
        || index.patches.len() > 3
        || m.size > LIMIT
    {
        return Err(invalid());
    }
    for p in &index.patches {
        if version(&p.from)? >= version(&m.version)?
            || p.size == 0
            || p.size > m.size * 4 / 5
            || !valid(&p.base)
            || !valid(&p.sha256)
        {
            return Err(invalid());
        }
    }
    Ok(index)
}
fn base_file() -> AppResult<Vec<u8>> {
    let mut bytes = Vec::new();
    File::open(std::env::current_exe()?)?
        .take(LIMIT + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > LIMIT {
        return Err(invalid());
    }
    Ok(bytes)
}
async fn index(m: &Manifest, mirror: &str) -> AppResult<Index> {
    let res = transport::asset(&m.repository, mirror, &m.version, INDEX, 5).await?;
    parse(&transport::read(res, MAX_MANIFEST).await?, m, &key()?)
}
pub(super) async fn find(m: &Manifest, mirror: &str) -> Option<Patch> {
    let fetch = async {
        if mirror.is_empty() {
            index(m, "").await
        } else {
            transport::first_ready(index(m, ""), index(m, mirror))
                .await
                .map(|v| v.0)
        }
    };
    let i = tokio::time::timeout(Duration::from_secs(6), fetch)
        .await
        .ok()?
        .ok()?;
    let p = i.patches.into_iter().find(|p| p.from == CURRENT)?;
    tokio::task::spawn_blocking(move || {
        Some(p).filter(|p| base_file().is_ok_and(|v| hash(&v) == p.base))
    })
    .await
    .ok()?
}
// Bound output independently of frame metadata. Both inputs and the reconstructed EXE are checked.
fn restore(
    base: &[u8],
    patch: &[u8],
    p: &Patch,
    m: &Manifest,
    mut out: impl Write,
) -> AppResult<()> {
    if patch.len() as u64 != p.size
        || hash(patch) != p.sha256
        || hash(base) != p.base
        || m.size > LIMIT
    {
        return Err(invalid());
    }
    let mut decoder = zstd::stream::read::Decoder::with_ref_prefix(BufReader::new(patch), base)?;
    decoder.window_log_max(WINDOW)?;
    let mut digest = digest::Context::new(&digest::SHA256);
    let mut n = 0;
    let mut buf = [0; 32768];
    loop {
        let count = decoder.read(&mut buf)?;
        if count == 0 {
            break;
        }
        n += count as u64;
        if n > m.size {
            return Err(invalid());
        }
        digest.update(&buf[..count]);
        out.write_all(&buf[..count])?;
    }
    verify_download(m, n, digest.finish())
}
pub(super) async fn apply(
    m: &Manifest,
    mirror: &str,
    p: Patch,
    report: impl Fn(Progress),
) -> AppResult<Staged> {
    let name = p.name(m);
    let mut metadata = m.clone();
    metadata.size = p.size;
    metadata.sha256 = p.sha256.clone();
    let (stream, other) = transport::choose(&metadata, mirror, &name).await?;
    let progress = |mut event: Progress| {
        event.stage = "patch";
        report(event)
    };
    let file = match download(&metadata, stream, progress).await {
        Ok(v) => v,
        Err(e) => {
            let route = other.ok_or(e)?;
            download(
                &metadata,
                transport::start(&metadata, &name, route, false).await?,
                progress,
            )
            .await?
        }
    };
    report(Progress {
        stage: "merge",
        received: p.size,
        total: p.size,
        speed: 0,
    });
    let target = m.clone();
    tokio::task::spawn_blocking(move || {
        let mut bytes = Vec::new();
        File::open(&file.path)?
            .take(p.size + 1)
            .read_to_end(&mut bytes)?;
        let path = util::exe_dir().join(format!(".xml-update-{}.part", uuid::Uuid::new_v4()));
        let mut out = File::create_new(&path)?;
        let staged = Staged {
            path,
            manifest: target,
        };
        restore(&base_file()?, &bytes, &p, &staged.manifest, &mut out)?;
        out.sync_all()?;
        Ok(staged)
    })
    .await
    .map_err(|_| invalid())?
}
fn encode(
    old: &Manifest,
    base: &[u8],
    m: &Manifest,
    exe: &[u8],
) -> AppResult<Option<(Patch, Vec<u8>)>> {
    verify_download(
        old,
        base.len() as u64,
        digest::digest(&digest::SHA256, base),
    )?;
    let mut z = zstd::stream::write::Encoder::with_ref_prefix(Vec::new(), 7, base)?;
    z.window_log(WINDOW)?;
    z.long_distance_matching(true)?;
    z.include_checksum(true)?;
    z.write_all(exe)?;
    let data = z.finish()?;
    let size = data.len() as u64;
    if size > m.size * 4 / 5 {
        return Ok(None);
    }
    let p = Patch {
        from: old.version.clone(),
        base: old.sha256.clone(),
        sha256: hash(&data),
        size,
    };
    restore(base, &data, &p, m, std::io::sink())?;
    Ok(Some((p, data)))
}
fn sign(m: &Manifest, patches: Vec<Patch>, pair: &Ed25519KeyPair) -> AppResult<Vec<u8>> {
    let index = Index {
        repository: m.repository.clone(),
        version: m.version.clone(),
        target: m.sha256.clone(),
        patches,
    };
    let signature = STANDARD.encode(pair.sign(&message(&index)?).as_ref());
    let raw = serde_json::to_vec(&Envelope { index, signature })?;
    parse(&raw, m, pair.public_key().as_ref())?;
    Ok(raw)
}
pub(super) async fn generate(
    mut exe: Vec<u8>,
    raw: &[u8],
    repo: &str,
) -> AppResult<(Vec<u8>, Assets)> {
    let m = authenticated_manifest(raw, repo, &key()?)?;
    let mut files = vec![];
    let mut patches = vec![];
    if version(&m.version)? <= Version::new(0, 8, 0) || m.size > LIMIT {
        return Ok((exe, files));
    }
    for v in transport::previous(repo, &m.version).await? {
        let get = |name, timeout| transport::asset(repo, "", &v, name, timeout);
        let old = authenticated_manifest(
            &transport::read(get("XML-update.json", 15).await?, MAX_MANIFEST).await?,
            repo,
            &key()?,
        )?;
        if old.version != v {
            return Err(invalid());
        }
        if old.size > LIMIT {
            continue;
        }
        let base = transport::read(get(transport::EXE, 300).await?, old.size as usize).await?;
        let target = m.clone();
        let (program, result) = tokio::task::spawn_blocking(move || {
            let r = encode(&old, &base, &target, &exe);
            (exe, r)
        })
        .await
        .map_err(|_| invalid())?;
        exe = program;
        if let Some((p, data)) = result? {
            files.push((p.name(&m), data));
            patches.push(p)
        }
    }
    if !patches.is_empty() {
        files.push((INDEX.into(), sign(&m, patches, &publisher::local_key()?)?))
    }
    Ok((exe, files))
}
#[cfg(feature = "release-tools")]
pub async fn release_patches(exe: Vec<u8>, manifest: &[u8]) -> AppResult<(Vec<u8>, Assets)> {
    generate(exe, manifest, DEFAULT_REPOSITORY).await
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn signed_roundtrip() {
        let rng = ring::rand::SystemRandom::new();
        let pair =
            Ed25519KeyPair::from_pkcs8(Ed25519KeyPair::generate_pkcs8(&rng).unwrap().as_ref())
                .unwrap();
        let base = std::env::var_os("XML_DELTA_BASE")
            .map(|v| fs::read(v).unwrap())
            .unwrap_or_else(|| {
                use ring::rand::SecureRandom;
                let mut b = vec![0; 512 * 1024];
                rng.fill(&mut b).unwrap();
                b
            });
        let mut next = base.clone();
        next[100..108].fill(1);
        next.extend_from_slice(b"simulation");
        if let Some(path) = std::env::var_os("XML_DELTA_TARGET") {
            next = fs::read(path).unwrap();
        }
        let manifest = |v: &str, b: &[u8]| Manifest {
            repository: DEFAULT_REPOSITORY.into(),
            version: v.into(),
            size: b.len() as u64,
            sha256: hash(b),
            notes: String::new(),
        };
        let old = manifest("0.8.0", &base);
        let mut m = manifest("0.8.1", &next);
        let (p, mut bytes) = encode(&old, &base, &m, &next).unwrap().unwrap();
        let mut raw = sign(&m, vec![p.clone()], &pair).unwrap();
        assert!(parse(&raw, &m, pair.public_key().as_ref()).is_ok());
        raw[40] ^= 1;
        assert!(parse(&raw, &m, pair.public_key().as_ref()).is_err());
        let start = Instant::now();
        let mut out = vec![];
        restore(&base, &bytes, &p, &m, &mut out).unwrap();
        assert_eq!(out, next);
        println!(
            "base {} target {} patch {} restore {:?}",
            base.len(),
            out.len(),
            bytes.len(),
            start.elapsed()
        );
        assert!(restore(&next, &bytes, &p, &m, std::io::sink()).is_err());
        m.size -= 1;
        assert!(restore(&base, &bytes, &p, &m, std::io::sink()).is_err());
        m.size += 1;
        bytes[0] ^= 1;
        assert!(restore(&base, &bytes, &p, &m, std::io::sink()).is_err());
    }
}
