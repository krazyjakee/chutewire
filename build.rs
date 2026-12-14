use std::{env, path::PathBuf};

fn main() {
    println!("cargo:rerun-if-env-changed=FRAMETAP_DIR");
    println!("cargo:rerun-if-changed=native");
    let root = env::var_os("FRAMETAP_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("vendor/frametap"));
    let header = std::fs::read_to_string(root.join("include/frametap/version.h"))
        .expect("FrameTap version.h is required");
    let version = header
        .lines()
        .find_map(|line| line.strip_prefix("#define FRAMETAP_VERSION "))
        .expect("missing FRAMETAP_VERSION");
    println!(
        "cargo:rustc-env=FRAMETAP_VERSION={}",
        version.trim_matches('"')
    );
    let src = root.join("src");
    let x11 = src.join("platform/linux/x11");
    for dir in [root.join("include"), src.clone()] {
        println!("cargo:rerun-if-changed={}", dir.display());
    }
    cc::Build::new()
        .cpp(true)
        .std("c++20")
        .include(root.join("include"))
        .include(src)
        .file(x11.join("x11_backend.cpp"))
        .file(x11.join("x11_screenshot.cpp"))
        .file("native/frametap.cpp")
        .compile("chutewire_capture");
    for library in ["X11", "Xext"] {
        println!("cargo:rustc-link-lib={library}");
    }
}
