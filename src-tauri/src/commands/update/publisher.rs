//! Sign a selected portable build on explicit publication or offline release export.
use super::*;
use ring::signature::{Ed25519KeyPair, KeyPair};
use std::io::Cursor;
use std::path::Path;

fn key_path() -> Option<PathBuf> {
    dirs::data_local_dir().map(|p| p.join("XML-Launcher").join("keys").join("update.pk8"))
}

// Only file presence controls the publication UI. The key is read and matched
// to this build's public key only when signing is explicitly requested.
pub(super) fn has_local_key() -> bool {
    key_path().is_some_and(|p| p.is_file())
}

pub(super) fn local_key() -> AppResult<Ed25519KeyPair> {
    let path = key_path().ok_or_else(|| AppError::inner("无法定位当前 Windows 用户目录"))?;
    let bytes = fs::read(path).map_err(|_| {
        AppError::inner(r"无法读取签名私钥。请还原 %LOCALAPPDATA%\XML-Launcher\keys\update.pk8")
    })?;
    let pair = Ed25519KeyPair::from_pkcs8_maybe_unchecked(&bytes)
        .map_err(|_| AppError::inner("签名私钥格式错误"))?;
    if pair.public_key().as_ref() != key()?.as_slice() {
        return Err(AppError::inner("签名私钥与启动器内置公钥不匹配"));
    }
    Ok(pair)
}

fn inspect_build(exe: &[u8], public: &[u8]) -> AppResult<String> {
    let invalid = || AppError::param("请选择 XML 的 Windows x64 绿色版 EXE");
    if !exe.starts_with(b"MZ") || exe.len() < 64 {
        return Err(invalid());
    }
    let pe = u32::from_le_bytes(exe[60..64].try_into().unwrap()) as usize;
    if !exe
        .get(pe..)
        .is_some_and(|data| data.starts_with(b"PE\0\0\x64\x86"))
    {
        return Err(invalid());
    }
    let marker = regex::bytes::Regex::new(
        r"(?-u)\x00XML:portable:([0-9]{1,20}\.[0-9]{1,20}\.[0-9]{1,20}):([a-zA-Z0-9+/]{43}=)\x00",
    )
    .expect("valid XML build marker");
    let mut found = marker.captures_iter(exe);
    let capture = found
        .next()
        .ok_or_else(|| AppError::param("请使用新构建的 XML 绿色版程序"))?;
    if found.next().is_some() || capture[2] != *STANDARD.encode(public).as_bytes() {
        return Err(AppError::param("程序的版本标识或更新公钥不匹配"));
    }
    let ver = version(std::str::from_utf8(&capture[1]).map_err(|_| invalid())?)?;
    if embedded_repository(&mut Cursor::new(exe), public)?.is_some() {
        return Err(AppError::param(
            "不能重复打包已发布的 EXE，请选择原始构建文件",
        ));
    }
    Ok(ver.to_string())
}

fn read_exe(path: &Path) -> AppResult<Vec<u8>> {
    if !path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
        || !path.symlink_metadata()?.is_file()
    {
        return Err(AppError::param("请选择本地 XML.exe 文件"));
    }
    let mut file = Vec::new();
    File::open(path)?
        .take(MAX_SIZE + 1)
        .read_to_end(&mut file)?;
    if file.len() as u64 > MAX_SIZE {
        return Err(AppError::param("更新文件超过 256 MB"));
    }
    Ok(file)
}

pub(super) fn read_version(path: &Path) -> AppResult<String> {
    inspect_build(&read_exe(path)?, &key()?)
}

pub(super) fn package(
    mut file: Vec<u8>,
    repo: &str,
    ver: &str,
    notes: &str,
    pair: &Ed25519KeyPair,
) -> AppResult<(Vec<u8>, Vec<u8>)> {
    let public = pair.public_key().as_ref();
    if inspect_build(&file, public)? != ver {
        return Err(AppError::param("文件版本与预览不一致，请重新选择程序"));
    }
    // The signed repository travels with the downloaded exe, including first installs.
    let sig = pair.sign(&[FOOTER, repo.as_bytes()].concat());
    file.extend_from_slice(repo.as_bytes());
    file.extend_from_slice(sig.as_ref());
    file.push(repo.len() as u8);
    file.extend_from_slice(FOOTER);
    if embedded_repository(&mut Cursor::new(&file), public)?.as_deref() != Some(repo) {
        return Err(AppError::inner("内置更新仓库校验失败"));
    }
    let manifest = Manifest {
        repository: repo.to_owned(),
        version: ver.to_owned(),
        sha256: hex(digest::digest(&digest::SHA256, &file)),
        size: file.len() as u64,
        notes: notes.to_owned(),
    };
    manifest.validate(repo)?;
    let signature = STANDARD.encode(pair.sign(&manifest.message()?).as_ref());
    let data = serde_json::to_vec(&Signed {
        manifest,
        signature,
    })?;
    authenticated_manifest(&data, repo, public)?;
    Ok((file, data))
}

/// Offline release tooling only. The target repository and version are fixed at build time.
#[cfg(feature = "release-tools")]
pub fn sign_release(path: &Path, notes: &str) -> AppResult<(Vec<u8>, Vec<u8>)> {
    let notes = notes.trim_start_matches('\u{feff}').trim();
    if notes.is_empty() || notes.len() > 16384 {
        return Err(AppError::param("更新说明不能为空，且不能超过 16 KB"));
    }
    let file = read_exe(path)?;
    package(file, DEFAULT_REPOSITORY, CURRENT, notes, &local_key()?)
}

pub(super) async fn publish(
    repository_input: String,
    token: String,
    path: &Path,
    ver: String,
    notes: String,
) -> AppResult<String> {
    let repo = normalize(&repository_input)?;
    if repo != repository()? {
        return Err(AppError::param("发布仓库已变化，请重新核对保存后的仓库"));
    }
    let ver = version(ver.trim())?.to_string();
    let notes = notes.trim();
    if notes.len() > 16384 {
        return Err(AppError::param("更新说明请控制在 16 KB 以内"));
    }
    let file = read_exe(path)?;
    let pair = local_key()?;
    let (file, manifest) = package(file, &repo, &ver, notes, &pair)?;
    github::publish(&repo, token, &ver, notes, file, manifest).await
}
