use std::{env, fs, path::PathBuf};

use everytest_plugin_sdk::{PluginError, Result};

/// A device that no other run uses, until this is dropped.
pub struct Lock(#[expect(dead_code, reason = "it is held by being open")] fs::File);

impl Lock {
    /// The lock of the device of that name, or nothing while another run has it.
    pub fn take(platform: &str, name: &str) -> Result<Option<Self>> {
        let home = env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from).unwrap_or_default();
        let directory = home.join(".cache/everytest").join(platform);
        fs::create_dir_all(&directory).map_err(PluginError::internal)?;
        let file = fs::File::create(directory.join(name)).map_err(PluginError::internal)?;
        Ok(file.try_lock().is_ok().then_some(Self(file)))
    }
}
