//! Self-update from taqueria's public GitHub releases: find a newer `taqueria-mac.zip`, download it,
//! check it against the SHA-256 GitHub publishes for it, unpack it, and swap it in for the running
//! app once that has quit. Sign-ins and settings live outside the app, so they stay.

use std::{
    path::{Path, PathBuf},
    process::Command,
};

use sha2::{Digest, Sha256};

pub use crate::release::{Release, newer};

const ASSET: &str = "taqueria-mac.zip";
const BUNDLE_ID: &str = "io.github.3otxe.taqueria";

/// A release newer than this build, if there is one. Blocking; call from a worker.
pub fn check() -> Result<Option<Release>, String> {
    crate::release::check(ASSET)
}

/// The app bundle this is running from.
fn bundle() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let app = exe.parent()?.parent()?.parent()?;
    app.extension().is_some_and(|x| x == "app").then(|| app.to_path_buf())
}

/// Running from a place it can replace itself in: an app bundle that isn't still on the disk image
/// or in the read-only copy macOS makes of a fresh download.
pub fn installed() -> bool {
    bundle().is_some_and(|b| !b.starts_with("/Volumes") && !b.to_string_lossy().contains("/AppTranslocation/"))
}

fn run(program: &str, args: &[&std::ffi::OsStr]) -> Result<String, String> {
    let out = Command::new(program).args(args).output().map_err(|e| format!("{program}: {e}"))?;
    if !out.status.success() {
        return Err(format!("{program}: {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

/// Download the release and unpack it, ready to swap in. Returns the unpacked app. Blocking.
pub fn download(r: &Release) -> Result<PathBuf, String> {
    if !installed() {
        return Err("move taqueria to Applications first".into());
    }
    // Only a release file of our own repository.
    if !r.url.starts_with("https://github.com/3otxe/taqueria/releases/download/") {
        return Err("not one of taqueria's release files".into());
    }
    let dir = crate::data_dir().join("updates");
    // Older downloads are done with.
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let zip = dir.join(ASSET);
    // curl, because GitHub sends release files through a redirect, and the app's own downloads
    // refuse those.
    let args = ["--fail", "--silent", "--show-error", "--location", "--proto", "=https", "--proto-redir", "=https", "--max-filesize", "400000000", "--output"];
    let mut args: Vec<&std::ffi::OsStr> = args.iter().map(std::ffi::OsStr::new).collect();
    args.extend([zip.as_os_str(), std::ffi::OsStr::new(&r.url)]);
    run("/usr/bin/curl", &args)?;
    unpack(&zip, &r.sha256, &r.version)
}

/// Check `zip` against its digest, unpack it beside itself, and make sure it's a whole, signed
/// taqueria of that version.
pub fn unpack(zip: &Path, sha256: &str, version: &str) -> Result<PathBuf, String> {
    let mut file = std::fs::File::open(zip).map_err(|e| e.to_string())?;
    let mut hash = Sha256::new();
    let mut buf = vec![0; 1 << 16];
    loop {
        let n = std::io::Read::read(&mut file, &mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
    }
    let got: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if got != sha256 {
        return Err("download didn't match its published checksum".into());
    }
    let dir = zip.with_extension("unpacked");
    run("/usr/bin/ditto", &["-x".as_ref(), "-k".as_ref(), zip.as_os_str(), dir.as_os_str()])?;
    let _ = std::fs::remove_file(zip);
    let app = dir.join("taqueria.app");
    run("/usr/bin/codesign", &["--verify".as_ref(), "--strict".as_ref(), app.as_os_str()])?;
    let info = app.join("Contents/Info.plist");
    let key = |k: &str| run("/usr/libexec/PlistBuddy", &["-c".as_ref(), format!("Print :{k}").as_ref(), info.as_os_str()]);
    if key("CFBundleIdentifier")? != BUNDLE_ID || key("CFBundleShortVersionString")? != version {
        return Err("the download isn't the taqueria it says it is".into());
    }
    Ok(app)
}

/// Replace `old` with `new` once the process `pid` is gone, then open it. The old app stays until
/// the new one is in place.
pub fn swap(old: &Path, new: &Path, pid: u32) -> std::io::Result<()> {
    const SCRIPT: &str = r#"
while kill -0 "$1" 2>/dev/null; do sleep 0.2; done
rm -rf "$2.old"
if mv "$2" "$2.old"; then
  if mv "$3" "$2"; then rm -rf "$2.old"; else rm -rf "$2"; mv "$2.old" "$2"; fi
fi
/usr/bin/open "$2"
"#;
    Command::new("/bin/sh").args(["-c", SCRIPT, "taqueria-update", &pid.to_string()]).arg(old).arg(new).spawn().map(drop)
}

/// Start the swap; the caller quits right after.
pub fn apply(new: &Path) -> std::io::Result<()> {
    let old = bundle().filter(|_| installed()).ok_or(std::io::ErrorKind::Unsupported)?;
    // Better to hear now that the folder can't be written than to quit and come back unchanged.
    let probe = old.with_extension("write-test");
    std::fs::File::create(&probe)?;
    std::fs::remove_file(&probe)?;
    if !new.exists() {
        return Err(std::io::ErrorKind::NotFound.into());
    }
    swap(&old, new, std::process::id())
}
