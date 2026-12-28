//! Desktop apps on a Mac, used through what they tell to assistive technology. They stay in the background: the mouse, the
//! keyboard and the front window belong to whoever sits there, and tests can use many apps at once.

#[cfg(target_os = "macos")]
mod app;
#[cfg(target_os = "macos")]
mod ax;
#[cfg(target_os = "macos")]
mod keys;
#[cfg(target_os = "macos")]
mod process;
#[cfg(target_os = "macos")]
mod session;

#[cfg(target_os = "macos")]
fn main() -> std::io::Result<()> {
    keys::learn();
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build()?;
    runtime.block_on(everytest_plugin_sdk::serve(session::Desktop))
}

#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("desktop apps can only be tested on a Mac so far");
    std::process::exit(1);
}
