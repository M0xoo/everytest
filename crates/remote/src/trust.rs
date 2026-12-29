//! Whether a program that a project names may run: it would have all the rights of this user.
//!
//! Everyone is asked once for each version of it, on their own computer. What was agreed to is written to a lock file as well,
//! which is all that CI goes by.

use std::{
    env, fs,
    io::{self, IsTerminal, Write},
    path::{Path, PathBuf},
};

use everytest_engine::{Error, Result};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::hash;

pub const LOCK: &str = "everytest.lock";

/// A program that a file of the project names.
pub struct Named<'a> {
    /// As the file calls it.
    pub name: &'a str,
    /// Its content, or the command itself.
    pub content: &'a [u8],
    /// The file that names it.
    pub by: &'a Path,
}

#[derive(Default, Serialize, Deserialize)]
struct Agreed {
    checksums: Vec<String>,
}

/// Makes sure that the user agreed to run it, asking if there is someone to ask.
pub fn agree(named: &Named<'_>) -> Result<()> {
    if env::var_os("CI").is_some() {
        return match locked(named.by, named.name) {
            Some(known) if known == hash(named.content) => Ok(()),
            Some(_) => Err(Error::Setup(format!(
                "{} is not what {LOCK} has a checksum of. Run the same command on your own computer, agree to it, and commit {LOCK}",
                named.name
            ))),
            None => Err(Error::Setup(format!(
                "{} is not in {LOCK}, and CI runs only what is. Run the same command on your own computer and commit {LOCK}",
                named.name
            ))),
        };
    }
    agree_to_all(std::slice::from_ref(named))
}

/// The same for all that one file names, in one question.
pub fn agree_to_all(named: &[Named<'_>]) -> Result<()> {
    let store = store().ok_or_else(|| Error::Setup("there is no home directory to remember what you agreed to".into()))?;
    let mut agreed: Agreed = fs::read(&store).ok().and_then(|text| serde_json::from_slice(&text).ok()).unwrap_or_default();
    let new: Vec<_> = named.iter().filter(|named| !agreed.checksums.contains(&hash(named.content))).collect();
    let Some(first) = new.first() else { return Ok(()) };
    let changed = |named: &&Named<'_>| locked(named.by, named.name).is_some_and(|known| known != hash(named.content));
    let has_changed = if new.iter().any(changed) { ", which is not the version in the lock file" } else { "" };
    let names = new.iter().map(|named| named.name).collect::<Vec<_>>();
    let (programs, them) = if new.len() == 1 {
        ("a program of its own to reach the machine", "It runs")
    } else {
        ("programs of its own to reach the machines", "They run")
    };
    let what = format!("{} names {programs}{has_changed}:\n\n    {}\n", first.by.display(), names.join("\n    "));
    if !io::stdin().is_terminal() || !io::stderr().is_terminal() {
        return Err(Error::Setup(format!(
            "{what}\n  That would run with your rights, so you have to agree first. Run the same command in a terminal to be asked"
        )));
    }
    eprint!("  {what}\n  {them} on this computer with your rights. Agree, now and from now on? [y/N] ");
    let _ = io::stderr().flush();
    let mut answer = String::new();
    let _ = io::stdin().read_line(&mut answer);
    if !matches!(answer.trim().to_lowercase().as_str(), "y" | "yes") {
        return Err(Error::Setup(format!("{} was not run", names.join(", "))));
    }
    agreed.checksums.extend(new.iter().map(|named| hash(named.content)));
    write(&store, &agreed)
}

/// Writes what runs to the lock file.
pub fn lock(named: &Named<'_>, version: Option<&str>) -> Result<()> {
    let checksum = hash(named.content);
    if locked(named.by, named.name).as_ref() == Some(&checksum) {
        return Ok(());
    }
    let file = lock_file(named.by);
    let mut all = read_lock(&file);
    let mut entry = Map::new();
    entry.extend(version.map(|version| ("version".to_owned(), version.into())));
    entry.insert("sha256".to_owned(), checksum.into());
    if !all["programs"].is_object() {
        all = json!({ "programs": {} });
    }
    all["programs"][named.name] = entry.into();
    write(&file, &all)
}

fn lock_file(by: &Path) -> PathBuf {
    by.with_file_name(LOCK)
}

fn read_lock(file: &Path) -> Value {
    fs::read(file).ok().and_then(|text| serde_json::from_slice(&text).ok()).unwrap_or_default()
}

fn locked(by: &Path, name: &str) -> Option<String> {
    Some(read_lock(&lock_file(by))["programs"][name]["sha256"].as_str()?.to_owned())
}

fn write(file: &Path, content: &impl Serialize) -> Result<()> {
    let text = serde_json::to_string_pretty(content).map_err(|error| Error::Setup(error.to_string()))?;
    let written = file.parent().map_or(Ok(()), fs::create_dir_all).and_then(|()| fs::write(file, text + "\n"));
    written.map_err(|source| Error::Io { context: format!("cannot write {}", file.display()), source })
}

/// Outside of the project, so that a project cannot agree with itself.
fn store() -> Option<PathBuf> {
    Some(settings()?.join("agreed.json"))
}

/// Where EveryTest keeps what belongs to this user.
pub fn settings() -> Option<PathBuf> {
    let settings = env::var_os("XDG_CONFIG_HOME")
        .filter(|path| !path.is_empty())
        .map(PathBuf::from)
        .or_else(|| Some(env::home_dir()?.join(".config")))?;
    Some(settings.join("everytest"))
}
