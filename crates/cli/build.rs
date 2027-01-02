//! Gives the program the stack on Windows that it has on other systems.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    // The main thread has 1 MB there, and a build without optimization needs more.
    if std::env::var("CARGO_CFG_TARGET_ENV").is_ok_and(|env| env == "msvc") {
        println!("cargo:rustc-link-arg-bins=/STACK:8388608");
    }
}
