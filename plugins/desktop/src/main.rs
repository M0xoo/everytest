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
    // Trial: reads what it freed.
    if std::env::var_os("FREED").is_some() {
        let one = Box::into_raw(Box::new([7u64; 12]));
        println!("{one:p}");
        // SAFETY: none, that is the point of it.
        let read = unsafe {
            drop(Box::from_raw(one));
            std::ptr::read_volatile(one)
        };
        println!("alive: {}", read[0]);
        std::process::abort();
    }
    #[cfg(windows)]
    windows::get_ready()?;
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build()?;
    #[cfg(windows)]
    if let (Ok(state), Ok(app)) = (std::env::var("STATE"), std::env::var("APP")) {
        runtime.block_on(windows::app::hammer(&state, std::path::Path::new(&app)));
        windows::leave(Ok(()));
    }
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
