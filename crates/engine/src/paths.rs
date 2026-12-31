//! Paths as people write them.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

/// The one name of a file or folder that has several. Windows answers `\\?\C:\shop`, which is hard to read and which not every
/// program takes.
pub fn canonical(path: &Path) -> io::Result<PathBuf> {
    let found = fs::canonicalize(path)?;
    let plain = found.to_str().and_then(|path| path.strip_prefix(r"\\?\")).filter(|path| !path.starts_with(r"UNC\"));
    Ok(plain.map(PathBuf::from).unwrap_or(found))
}
