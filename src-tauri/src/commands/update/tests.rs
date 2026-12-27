use super::*;
use ring::{
    rand::SystemRandom,
    signature::{Ed25519KeyPair, KeyPair},
};
use std::io::Cursor;

const REPO: &str = "example/xml";

fn temporary_key() -> Ed25519KeyPair {
    let doc = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
    Ed25519KeyPair::from_pkcs8(doc.as_ref()).unwrap()
}

fn portable_build(pair: &Ed25519KeyPair) -> Vec<u8> {
    let mut file = vec![0; 64];
    file[..2].copy_from_slice(b"MZ");
    file[60..64].copy_from_slice(&64u32.to_le_bytes());
    file.extend_from_slice(b"PE\0\0\x64\x86");
    let key = STANDARD.encode(pair.public_key().as_ref());
    file.extend_from_slice(format!("\0XML:portable:{CURRENT}:{key}\0").as_bytes());
    file
}

#[test]
fn normalize_only_github_repositories() {
    assert_eq!(normalize("  ").unwrap(), "");
    assert_eq!(normalize("Example/XML").unwrap(), REPO);
    assert_eq!(
        normalize(" https://github.com/Example/XML.git/ ").unwrap(),
        REPO
    );
    for input in [
        "https://github.com/MELOONG-Git/PCL.git",
        "Meloong-Git/PCL",
        "https://example.org/user/repo",
        "a/b/releases",
        "../x",
        "a/..",
        "a/b?x",
        "a/b#x",
        "-a/b",
        "a--b/c",
        "a/",
        "/b",
        "a/%2fb",
    ] {
        assert!(normalize(input).is_err(), "{input}");
    }
}

#[test]
fn automatic_mirror_is_scoped_to_the_xml_repository() {
    let prefs: Preferences = serde_json::from_str(
        r#"{"repository":"https://github.com/xiaoming137891/XML-Launcher","auto_check":false}"#,
    )
    .unwrap();
    let mut prefs = prefs.validated().unwrap();
    assert_eq!(prefs.mirror_url(), DEFAULT_MIRROR);
    assert_eq!(
        transport::normalize_mirror(DEFAULT_MIRROR).unwrap(),
        DEFAULT_MIRROR
    );
    assert!(prefs.mirror.is_empty());
    assert!(!prefs.auto_check);
    assert!(serde_json::to_value(&prefs)
        .unwrap()
        .get("mirror")
        .is_none());

    prefs.mirror = "https://cdn.example.com/xml".into();
    assert_eq!(prefs.mirror_url(), "https://cdn.example.com/xml");
    prefs.repository = REPO.into();
    assert_eq!(prefs.mirror_url(), "https://cdn.example.com/xml");
    prefs.mirror.clear();
    assert_eq!(prefs.mirror_url(), "");
}

#[test]
fn only_newer_stable_builds_are_available() {
    for invalid in ["v1.2.3", "1.2", "1.0.0-rc.1", "1.0.0+local", "01.2.3"] {
        assert!(version(invalid).is_err());
    }
    let mut m = Manifest {
        repository: REPO.into(),
        version: CURRENT.into(),
        sha256: "0".repeat(64),
        size: 1,
        notes: String::new(),
    };
    assert!(!m.available().unwrap());
    m.version = "0.0.0".into();
    assert!(!m.available().unwrap());
    let mut next = version(CURRENT).unwrap();
    next.patch += 1;
    m.version = next.to_string();
    assert!(m.available().unwrap());
    assert!(version("1.10.0").unwrap() > version("1.9.9").unwrap());
}

#[test]
fn package_round_trip_and_verify_the_exact_bytes() {
    let pair = temporary_key();
    let public = pair.public_key().as_ref();
    let file = portable_build(&pair);
    assert!(embedded_repository(&mut Cursor::new(&file), public)
        .unwrap()
        .is_none());
    let (file, data) = publisher::package(file, REPO, CURRENT, "说明\n第二行", &pair).unwrap();
    let repo = embedded_repository(&mut Cursor::new(&file), public)
        .unwrap()
        .unwrap();
    assert_eq!(repo, REPO);
    let m = authenticated_manifest(&data, &repo, public).unwrap();
    assert_eq!(m.version, CURRENT);
    assert_eq!(m.notes, "说明\n第二行");
    let hash = digest::digest(&digest::SHA256, &file);
    let len = file.len() as u64;
    verify_download(&m, len, hash).unwrap();
    assert!(verify_download(&m, len - 1, hash).is_err());
    assert!(verify_download(&m, len, digest::digest(&digest::SHA256, b"different")).is_err());
    assert!(publisher::package(file, REPO, CURRENT, "", &pair).is_err());
}

#[test]
fn reject_tampered_or_misdirected_manifests() {
    let pair = temporary_key();
    let public = pair.public_key().as_ref();
    let (_, data) = publisher::package(portable_build(&pair), REPO, CURRENT, "v1", &pair).unwrap();
    assert!(authenticated_manifest(&data, "other/repo", public).is_err());
    assert!(authenticated_manifest(&data, REPO, temporary_key().public_key().as_ref()).is_err());
    let mut altered: Signed = serde_json::from_slice(&data).unwrap();
    altered.manifest.notes.push('!');
    assert!(authenticated_manifest(&serde_json::to_vec(&altered).unwrap(), REPO, public).is_err());
    let mut extra: serde_json::Value = serde_json::from_slice(&data).unwrap();
    extra["manifest"]["url"] = serde_json::json!("https://example.org/file");
    assert!(authenticated_manifest(&serde_json::to_vec(&extra).unwrap(), REPO, public).is_err());
    assert!(authenticated_manifest(&vec![0; MAX_MANIFEST + 1], REPO, public).is_err());
}

#[test]
fn reject_invalid_repository_trailers() {
    let pair = temporary_key();
    let public = pair.public_key().as_ref();
    let (mut file, _) =
        publisher::package(portable_build(&pair), REPO, CURRENT, "", &pair).unwrap();
    let length = file.len() - FOOTER.len() - 1;
    file[length - 64 - REPO.len()] ^= 1;
    assert!(embedded_repository(&mut Cursor::new(&file), public).is_err());
    file[length] = 255;
    assert!(embedded_repository(&mut Cursor::new(&file), public).is_err());
}

#[test]
fn publisher_requires_matching_portable_x64_build() {
    let pair = temporary_key();
    let file = portable_build(&pair);
    assert!(publisher::package(file.clone(), REPO, "0.0.0", "", &pair).is_err());
    assert!(publisher::package(file.clone(), REPO, CURRENT, "", &temporary_key()).is_err());
    let mut wrong_arch = file.clone();
    wrong_arch[68] = 0;
    assert!(publisher::package(wrong_arch, REPO, CURRENT, "", &pair).is_err());
    let mut ambiguous = file.clone();
    ambiguous.extend_from_slice(&file);
    assert!(publisher::package(ambiguous, REPO, CURRENT, "", &pair).is_err());
    let mut legacy = file;
    legacy[71..84].fill(0);
    assert!(publisher::package(legacy, REPO, CURRENT, "", &pair).is_err());
}

#[test]
fn old_config_loads_without_mirror_or_publication_privileges() {
    let prefs: Preferences = serde_json::from_str(
        r#"{"repository":"Example/XML","auto_check":false,"can_publish":true}"#,
    )
    .unwrap();
    let prefs = prefs.validated().unwrap();
    assert_eq!(prefs.repository, REPO);
    assert!(!prefs.auto_check);
    assert!(prefs.mirror.is_empty());
    let saved = serde_json::to_value(prefs).unwrap();
    assert!(saved.get("can_publish").is_none());
    assert!(saved.get("mirror").is_none());
}

#[test]
fn read_real_build_marker_when_supplied() {
    if let Some(path) = std::env::var_os("XML_TEST_EXECUTABLE") {
        assert_eq!(
            publisher::read_version(std::path::Path::new(&path)).unwrap(),
            CURRENT
        );
    }
}

// Opt in explicitly. Uses the real endpoints and deletes the staged download
// without installing it or touching the user's launcher configuration.
#[tokio::test]
#[ignore = "downloads the latest signed XML release"]
async fn live_mirror_and_automatic_download() {
    let manifest = transport::fetch(DEFAULT_REPOSITORY, DEFAULT_MIRROR)
        .await
        .unwrap()
        .unwrap();
    let (transfer, fallback) = transport::choose(&manifest, DEFAULT_MIRROR, transport::EXE).await.unwrap();
    assert!(fallback.is_some());
    assert!(!transfer.prefix.is_empty());
    eprintln!("Selected {}", transfer.response.url().host_str().unwrap());
    let staged = download(&manifest, transfer, |_| {}).await.unwrap();
    let path = staged.path.clone();
    assert_eq!(fs::metadata(&path).unwrap().len(), manifest.size);
    assert_eq!(
        hex(digest::digest(&digest::SHA256, &fs::read(&path).unwrap())),
        manifest.sha256
    );
    drop(staged);
    assert!(!path.exists());
}
