//! Windows has no background sessions yet: every run starts on its own.

use std::path::{Path, PathBuf};

use crate::{Error, Options, Output, Result};

#[derive(Default)]
pub struct Stopped {
    pub ended: Vec<PathBuf>,
    pub left: Vec<PathBuf>,
}

pub async fn run(_: &Path, _: &Options, _: impl Fn(Output)) -> Result<Option<Result<bool>>> {
    Ok(None)
}

pub async fn stop(_: Option<&Path>) -> Result<Stopped> {
    Ok(Stopped::default())
}

pub async fn serve(_: PathBuf) -> Result<()> {
    Err(Error::Setup("there are no background sessions on Windows yet".into()))
}
