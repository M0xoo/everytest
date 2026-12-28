//! What it takes to start an app.

use std::{collections::HashMap, path::Path};

pub struct Start<'a> {
    /// A program, or on a Mac a directory that ends in `.app`.
    pub app: &'a Path,
    pub args: &'a [String],
    pub env: &'a HashMap<String, String>,
    pub directory: &'a Path,
    pub log: &'a Path,
    /// Whether its windows can be seen, behind that of the app in front.
    #[cfg(target_os = "macos")]
    pub shown: bool,
    #[cfg(target_os = "linux")]
    pub display: crate::linux::Kind,
}
