//! Windows (D-104): the main thread of a Windows program gets 1 MB of stack (macOS gives 8 MB); the
//! command line's large `main` overflowed it. MSVC's linker gives `cortex.exe` 8 MB, as on the Mac.
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").is_ok_and(|os| os == "windows")
        && std::env::var("CARGO_CFG_TARGET_ENV").is_ok_and(|env| env == "msvc")
    {
        println!("cargo:rustc-link-arg-bins=/STACK:8388608");
    }
}
