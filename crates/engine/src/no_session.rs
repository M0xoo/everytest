//! Windows has no background sessions yet: every run starts on its own.

use std::path::{Path, PathBuf};

use crate::{Error, Options, Result};

pub async fn run(_: &Path, _: &Options) -> Option<Result<bool>> {
    None
}

pub async fn ensure(_: &Path) {}

pub async fn stop_all() -> usize {
    0
}

pub async fn serve(_: PathBuf) -> Result<()> {
    Err(Error::Setup("there are no background sessions on Windows yet".into()))
}
