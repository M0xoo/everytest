//! A copy of a project to run its tests in, away from the files somebody is working on.

use std::{
    fs, io,
    path::{Path, PathBuf},
    process::{Command, Stdio, id},
    sync::atomic::{AtomicUsize, Ordering},
};

use everytest_engine::{Error, Result};

/// What earlier runs left behind, which no copy needs.
const LEFT_BEHIND: &[&str] = &[".everytest", "test-results", "playwright-report", "blob-report"];

/// The answer of Git in `directory`.
pub fn git(directory: &Path, arguments: &[&str]) -> Result<Vec<u8>> {
    let output = Command::new("git").arg("-C").arg(directory).args(arguments).output();
    let output = output.map_err(|source| Error::Io { context: "cannot run git".into(), source })?;
    if output.status.success() {
        return Ok(output.stdout);
    }
    Err(Error::Setup(format!("git {}: {}", arguments.join(" "), String::from_utf8_lossy(&output.stderr).trim())))
}

pub fn git_text(directory: &Path, arguments: &[&str]) -> Result<String> {
    Ok(String::from_utf8_lossy(&git(directory, arguments)?).trim_end().to_owned())
}

/// The names in an answer of Git that ends each with a zero.
pub fn git_names(directory: &Path, arguments: &[&str]) -> Result<Vec<String>> {
    let names = String::from_utf8_lossy(&git(directory, arguments)?).into_owned();
    Ok(names.split('\0').filter(|name| !name.is_empty()).map(ToOwned::to_owned).collect())
}

/// Is removed when it is dropped.
pub struct Copy {
    pub root: PathBuf,
}

impl Copy {
    fn empty() -> Result<Self> {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let name = format!("everytest-proof-{}-{}", id(), COUNT.fetch_add(1, Ordering::Relaxed));
        let failed = |source| Error::Io { context: "cannot make a folder for a copy of the project".into(), source };
        let copy = Self { root: std::env::temp_dir().canonicalize().map_err(failed)?.join(name) };
        fs::create_dir(&copy.root).map_err(failed)?;
        Ok(copy)
    }

    /// Copies the repository at `top` as it is now. What Git ignores, such as `node_modules`, is linked to.
    pub fn of(top: &Path) -> Result<Self> {
        let copy = Self::empty()?;
        let failed = |source| Error::Io { context: "cannot copy the project".into(), source };
        for name in git_names(top, &["ls-files", "-z", "--cached", "--others", "--exclude-standard"])? {
            let (from, to) = (top.join(&name), copy.root.join(&name));
            // One that is deleted is still known to Git, and another repository is a folder to it.
            let Ok(kind) = from.symlink_metadata() else { continue };
            make_folder(&to).map_err(failed)?;
            if kind.is_symlink() {
                fs::read_link(&from).and_then(|target| link(&target, &to, from.is_dir())).map_err(failed)?;
            } else if kind.is_file() {
                fs::copy(&from, &to).map_err(failed)?;
            } else {
                link(&from, &to, true).map_err(failed)?;
            }
        }
        copy.link_ignored(top).map(|()| copy)
    }

    /// Copies the repository as it was in `commit`, with links to what Git ignores now.
    pub fn at(top: &Path, commit: &str) -> Result<Self> {
        let copy = Self::empty()?;
        let failed = |source| Error::Io { context: format!("cannot copy {commit}"), source };
        let mut archive = Command::new("git")
            .arg("-C")
            .arg(top)
            .args(["archive", "--format=tar", commit])
            // On Windows it would hang at its start with an input that we are reading ourselves, as over MCP.
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(failed)?;
        let input = archive.stdout.take().map_or_else(Stdio::null, Stdio::from);
        let unpacked = Command::new("tar").args(["-x", "-f", "-", "-C"]).arg(&copy.root).stdin(input).status().map_err(failed)?;
        if !archive.wait().map_err(failed)?.success() || !unpacked.success() {
            return Err(Error::Setup(format!("cannot copy {commit}")));
        }
        copy.link_ignored(top).map(|()| copy)
    }

    fn link_ignored(&self, top: &Path) -> Result<()> {
        let failed = |source| Error::Io { context: "cannot copy the project".into(), source };
        for name in git_names(top, &["ls-files", "-z", "--others", "--ignored", "--exclude-standard", "--directory"])? {
            let name = name.trim_end_matches('/');
            if name.split('/').any(|part| LEFT_BEHIND.contains(&part)) {
                continue;
            }
            let (from, to) = (top.join(name), self.root.join(name));
            if to.symlink_metadata().is_err() {
                make_folder(&to).and_then(|()| link(&from, &to, from.is_dir())).map_err(failed)?;
            }
        }
        Ok(())
    }

    /// Puts `text` in the file called `name`, or takes the file away.
    pub fn put(&self, name: &str, text: Option<&[u8]>) -> Result<()> {
        let file = self.root.join(name);
        let done = match text {
            Some(text) => make_folder(&file).and_then(|()| fs::write(&file, text)),
            None => {
                fs::remove_file(&file).or_else(|error| if error.kind() == io::ErrorKind::NotFound { Ok(()) } else { Err(error) })
            }
        };
        done.map_err(|source| Error::Io { context: format!("cannot write {}", file.display()), source })
    }
}

impl Drop for Copy {
    fn drop(&mut self) {
        // Links in it are removed, and not what they lead to.
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn make_folder(file: &Path) -> io::Result<()> {
    file.parent().map_or(Ok(()), fs::create_dir_all)
}

#[cfg(unix)]
fn link(from: &Path, to: &Path, _: bool) -> io::Result<()> {
    std::os::unix::fs::symlink(from, to)
}

#[cfg(windows)]
fn link(from: &Path, to: &Path, is_folder: bool) -> io::Result<()> {
    if is_folder { std::os::windows::fs::symlink_dir(from, to) } else { std::os::windows::fs::symlink_file(from, to) }
}
