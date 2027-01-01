//! Self-update from taqueria's public GitHub releases: find a newer `taqueria-setup.exe`, download
//! it, check it against the SHA-256 GitHub publishes for it, and run it (the installer replaces the
//! app in place, keeps your data and starts the new version).

use std::path::PathBuf;

use serde_json::Value;
use sha2::{Digest, Sha256};

const ASSET: &str = "taqueria-setup.exe";
/// The installer is ~32 MB; anything far past that isn't ours.
const MAX_SETUP: usize = 200 * 1024 * 1024;

pub use crate::release::{Release, newer};

pub fn parse_latest(v: &Value) -> Option<Release> {
    crate::release::parse(v, ASSET)
}

/// A release newer than this build, if there is one. Blocking; call from a worker.
pub fn check() -> Result<Option<Release>, String> {
    crate::release::check(ASSET)
}

/// This copy was installed (not a dev build), so it may update itself.
pub fn installed() -> bool {
    std::env::current_exe().ok().and_then(|p| p.file_name().map(|n| n.eq_ignore_ascii_case("taqueria.exe"))).unwrap_or(false)
}

/// Download the release's setup into `%LOCALAPPDATA%\Lumen\updates` and verify it. Blocking.
/// shortcut: holds the whole download in memory (~32 MB, briefly), stream to disk if it grows.
pub fn download(r: &Release) -> Result<PathBuf, String> {
    let bytes = crate::cdn::get_github(&r.url, MAX_SETUP)?;
    let got: String = Sha256::digest(&bytes).iter().map(|b| format!("{b:02x}")).collect();
    if got != r.sha256 {
        return Err("download didn't match its published checksum".into());
    }
    let dir = PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or("no LOCALAPPDATA")?).join("Lumen").join("updates");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    // Older downloads are done with.
    for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
        let _ = std::fs::remove_file(e.path());
    }
    let path = dir.join(format!("taqueria-setup-{}.exe", r.version));
    std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
    Ok(path)
}

/// Start the downloaded installer. It closes this app, installs over it and starts the new one.
pub fn apply(setup: &std::path::Path) -> std::io::Result<()> {
    std::process::Command::new(setup).spawn().map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_and_release_parsing() {
        assert!(newer("0.1.10", "0.1.9") && newer("0.2.0", "0.1.99") && !newer("0.1.1", "0.1.1") && !newer("0.1.0", "0.1.1"));
        assert!(newer("0.3.3-beta", "0.3.2") && !newer("0.3.3-beta", "0.3.3"));
        assert!(newer("0.4.0", "0.4.0-beta.1") && newer("0.4.0-beta.2", "0.4.0-beta.1") && !newer("0.4.0-beta.1", "0.4.0"));
        let v = serde_json::json!({"tag_name": "v0.1.2", "assets": [
            {"name": "other.zip", "browser_download_url": "https://github.com/x", "digest": "sha256:aa"},
            {"name": "taqueria-setup.exe", "browser_download_url": "https://github.com/3otxe/taqueria/releases/download/v0.1.2/taqueria-setup.exe", "digest": "sha256:AB12"}]});
        assert_eq!(parse_latest(&v), Some(Release { version: "0.1.2".into(), url: "https://github.com/3otxe/taqueria/releases/download/v0.1.2/taqueria-setup.exe".into(), sha256: "ab12".into(), notes: vec![] }));
        assert_eq!(crate::release::notes("- clicks work now\n\nreadme\n\n\nbuilt by github actions from abc\n\nsha256 `x`"), ["clicks work now", "readme"]);
        let no_digest = serde_json::json!({"tag_name": "v9", "assets": [{"name": "taqueria-setup.exe", "browser_download_url": "https://github.com/x"}]});
        assert_eq!(parse_latest(&no_digest), None, "nothing unverifiable");
    }
}
