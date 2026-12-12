//! Embeds the taqueria icon as resource 1 (exe, taskbar, tray). Skipped if the Windows SDK's rc.exe isn't around.
use std::{env, path::PathBuf, process::Command};

fn rc_exe() -> Option<PathBuf> {
    if let Some(p) = env::var_os("RC") {
        return Some(p.into());
    }
    let kits = PathBuf::from(r"C:\Program Files (x86)\Windows Kits\10\bin");
    let mut versions: Vec<PathBuf> = std::fs::read_dir(&kits).ok()?.flatten().map(|e| e.path().join(r"x64\rc.exe")).filter(|p| p.exists()).collect();
    versions.sort();
    versions.pop()
}

fn main() {
    println!("cargo:rerun-if-changed=app.rc");
    println!("cargo:rerun-if-changed=../../assets/brand/taqueria.ico");
    let Some(rc) = rc_exe() else {
        println!("cargo:warning=rc.exe not found; building without the taqueria icon");
        return;
    };
    let res = PathBuf::from(env::var("OUT_DIR").unwrap()).join("app.res");
    let ok = Command::new(rc).args(["/nologo", "/fo"]).arg(&res).arg("app.rc").status().is_ok_and(|s| s.success());
    if ok {
        println!("cargo:rustc-link-arg-bins={}", res.display());
    } else {
        println!("cargo:warning=rc.exe failed; building without the taqueria icon");
    }
}
