// Compiles the Swift bridge to FoundationModels (Swift-only API) into a static library.
use std::{env, process::Command};

fn run(cmd: &mut Command) -> String {
    let out = cmd.output().expect("failed to run tool");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8(out.stdout).unwrap().trim().to_string()
}

fn main() {
    println!("cargo:rerun-if-changed=src/bridge.swift");
    let out = env::var("OUT_DIR").unwrap();
    run(Command::new("xcrun").args([
        "swiftc", "-O", "-parse-as-library", "-emit-library", "-static",
        "-module-name", "AIBridge", "-target", "arm64-apple-macos26.0",
        "src/bridge.swift", "-o", &format!("{out}/libaibridge.a"),
    ]));
    let sdk = run(Command::new("xcrun").args(["--show-sdk-path"]));
    let swiftc = run(Command::new("xcrun").args(["--find", "swiftc"]));
    let toolchain_lib = std::path::Path::new(&swiftc).parent().unwrap().join("../lib/swift/macosx");
    println!("cargo:rustc-link-search=native={out}");
    println!("cargo:rustc-link-lib=static=aibridge");
    println!("cargo:rustc-link-search=native={sdk}/usr/lib/swift");
    println!("cargo:rustc-link-search=native={}", toolchain_lib.display());
    println!("cargo:rustc-link-arg=-Wl,-rpath,/usr/lib/swift");
    println!("cargo:rustc-link-lib=framework=FoundationModels");
    println!("cargo:rustc-link-lib=framework=Foundation");
}
