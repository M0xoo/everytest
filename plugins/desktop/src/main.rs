//! Desktop apps on a Mac, on Windows and on Linux, used through what they tell to assistive technology. They stay in the background: the
//! mouse, the keyboard and the front window belong to whoever sits there, and tests can use many apps at once.

#[cfg(target_os = "macos")]
mod app;
#[cfg(target_os = "macos")]
mod ax;
#[cfg(target_os = "macos")]
mod crash;
#[cfg(target_os = "macos")]
mod keys;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod process;
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
#[cfg_attr(target_os = "linux", expect(dead_code, reason = "a display knows what is in front"))]
mod seen;
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
mod session;
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
mod start;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "linux")]
use linux::app;
#[cfg(windows)]
use windows::app;

#[cfg(any(target_os = "linux", target_os = "macos", windows))]
fn main() -> std::io::Result<()> {
    #[cfg(target_os = "macos")]
    if let Some(error) = crash::become_another() {
        return Err(error);
    }
    #[cfg(target_os = "macos")]
    keys::learn();
    #[cfg(windows)]
    windows::get_ready()?;
    #[cfg(windows)]
    if let (Ok(mode), Ok(state), Ok(app)) = (std::env::var("HAMMER"), std::env::var("STATE"), std::env::var("APP")) {
        windows::app::hammer(&mode, &state, std::path::Path::new(&app));
        windows::leave(Ok(()));
    }
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build()?;
    let served = runtime.block_on(everytest_plugin_sdk::serve(session::Desktop));
    #[cfg(windows)]
    windows::leave(served);
    #[cfg(not(windows))]
    served
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
fn main() {
    eprintln!("desktop apps can only be tested on a Mac, on Windows and on Linux");
    std::process::exit(1);
}
