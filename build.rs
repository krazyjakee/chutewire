fn main() {
    println!("cargo:rerun-if-changed=native");
    println!("cargo:rerun-if-changed=vendor/frametap");
    cc::Build::new()
        .cpp(true)
        .std("c++20")
        .include("vendor/frametap/include")
        .include("vendor/frametap/src")
        .file("vendor/frametap/src/platform/linux/x11/x11_backend.cpp")
        .file("vendor/frametap/src/platform/linux/x11/x11_screenshot.cpp")
        .file("native/frametap.cpp")
        .compile("chutewire_capture");
    for library in ["X11", "Xext"] {
        println!("cargo:rustc-link-lib={library}");
    }
}
