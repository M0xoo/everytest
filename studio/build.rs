//! Gives the program for Windows its icon.

fn main() {
    println!("cargo:rerun-if-changed=icon.ico");
    #[cfg(windows)]
    winresource::WindowsResource::new().set_icon("icon.ico").compile().unwrap();
}
