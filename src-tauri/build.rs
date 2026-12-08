use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    #[cfg(target_os = "macos")]
    compile_swift_bridge();

    tauri_build::build();
}

#[cfg(target_os = "macos")]
fn compile_swift_bridge() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let swift_src = manifest_dir.join("swift").join("AeraNativeBridge.swift");
    println!("cargo:rerun-if-changed={}", swift_src.display());

    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let lib_path = out_dir.join("libaera_native.a");

    let status = Command::new("swiftc")
        .args([
            "-emit-library",
            "-static",
            "-parse-as-library",
            "-module-name",
            "AeraNativeBridge",
            "-O",
            "-o",
        ])
        .arg(&lib_path)
        .arg(&swift_src)
        .status()
        .expect("Failed to execute swiftc to build AeraNativeBridge.swift");

    if !status.success() {
        panic!("swiftc failed to compile AeraNativeBridge.swift");
    }

    println!("cargo:rustc-link-search=native={}", out_dir.display());
    println!("cargo:rustc-link-lib=static=aera_native");
    println!("cargo:rustc-link-search=native=/usr/lib/swift");
    println!("cargo:rustc-link-arg=-Wl,-rpath,/usr/lib/swift");
    println!("cargo:rustc-link-lib=framework=EventKit");
    println!("cargo:rustc-link-lib=framework=UserNotifications");
    println!("cargo:rustc-link-lib=framework=PDFKit");
    println!("cargo:rustc-link-lib=framework=AppKit");
    println!("cargo:rustc-link-lib=framework=CoreGraphics");
    println!("cargo:rustc-link-lib=framework=AVFoundation");
    println!("cargo:rustc-link-lib=framework=Speech");
    println!("cargo:rustc-link-lib=framework=Foundation");

    // In `tauri dev` (debug profile), embed Info.plist directly into the Mach-O binary so macOS TCC
    // sees NSMicrophoneUsageDescription & NSSpeechRecognitionUsageDescription without SIGABRT crash.
    if env::var("PROFILE").as_deref() == Ok("debug") {
        let info_plist = manifest_dir.join("Info.plist");
        if info_plist.exists() {
            println!("cargo:rerun-if-changed={}", info_plist.display());
            println!(
                "cargo:rustc-link-arg=-Wl,-sectcreate,__TEXT,__info_plist,{}",
                info_plist.display()
            );
        }
    }
}
