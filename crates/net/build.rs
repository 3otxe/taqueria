//! On the Mac, builds `mac/*.swift` (AppKit, WebKit, AVFoundation) into a static library.
use std::{env, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=mac");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        return;
    }
    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    let arch = if env::var("CARGO_CFG_TARGET_ARCH").unwrap() == "aarch64" { "arm64" } else { "x86_64" };
    let tool = |args: &[&str]| {
        let o = Command::new("xcrun").args(args).output().expect("xcrun: are Apple's command line tools installed?");
        String::from_utf8(o.stdout).unwrap().trim().to_owned()
    };
    let swiftc = tool(&["--find", "swiftc"]);
    let mut files: Vec<_> = std::fs::read_dir("mac").unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "swift")).collect();
    files.sort();
    let ok = Command::new(&swiftc)
        .args(["-emit-library", "-static", "-parse-as-library", "-O", "-whole-module-optimization", "-swift-version", "5", "-module-name", "TaqueriaMac", "-target"])
        .arg(format!("{arch}-apple-macosx15.0"))
        .args(["-sdk", &tool(&["--sdk", "macosx", "--show-sdk-path"]), "-o"])
        .arg(out.join("libtaqueria_mac.a"))
        .args(files)
        .status()
        .is_ok_and(|s| s.success());
    assert!(ok, "the Swift part didn't build");
    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-lib=static=taqueria_mac");
    // Swift's own libraries: the system has them, the toolchain has the stubs for older systems.
    println!("cargo:rustc-link-search=native=/usr/lib/swift");
    println!("cargo:rustc-link-search=native={}", PathBuf::from(&swiftc).parent().unwrap().join("../lib/swift/macosx").display());
}
