//! Runs tests in a small Linux machine of their own. This program is on both sides: outside it starts machines, and inside
//! each it is the first process.

#[cfg(target_os = "linux")]
mod files;
#[cfg(target_os = "linux")]
mod guest;
#[cfg(any(target_os = "linux", test))]
mod image;
#[cfg(any(target_os = "linux", all(test, unix)))]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
mod kept;
#[cfg_attr(not(target_os = "linux"), path = "elsewhere.rs")]
#[cfg_attr(target_os = "linux", path = "firecracker.rs")]
mod machine;
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
mod network;
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
mod options;
mod sandbox;
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
mod talk;

fn main() -> std::io::Result<()> {
    #[cfg(target_os = "linux")]
    if std::process::id() == 1 {
        guest::run();
    }
    let runtime = tokio::runtime::Runtime::new()?;
    let served = runtime.block_on(everytest_plugin_sdk::serve(sandbox::Sandbox));
    // It may still wait for another run that makes the same disk, and nobody needs that any more.
    runtime.shutdown_timeout(std::time::Duration::from_secs(3));
    served
}
