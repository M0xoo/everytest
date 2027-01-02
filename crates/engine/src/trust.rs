//! Whether a program that a project names may run: it would have all the rights of this user.
//!
//! Everyone is asked once for each version of it, on their own computer. What was agreed to is written to a lock file as well,
//! which is all that CI goes by.

use std::{
    env, fmt, fs,
    io::{self, IsTerminal, Write},
    path::{Path, PathBuf},
    slice,
};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::{Error, Result, hash};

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

/// What a user has to agree to before a program runs.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Question {
    name: String,
    checksums: Vec<String>,
    what: String,
}

impl fmt::Display for Question {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}\n  It would run with your rights, so you have to agree first. Run the same command in a terminal to be asked",
            self.what
        )
    }
}

impl Question {
    /// Asks whoever sits at the terminal, and remembers a yes.
    pub fn ask(self) -> Result<()> {
        if !io::stdin().is_terminal() || !io::stderr().is_terminal() {
            return Err(Error::Asks(self));
        }
        eprint!("  {}\n  It runs on this computer with your rights. Run it, now and from now on? [y/N] ", self.what);
        let _ = io::stderr().flush();
        let mut answer = String::new();
        let _ = io::stdin().read_line(&mut answer);
        if !matches!(answer.trim().to_lowercase().as_str(), "y" | "yes") {
            return Err(Error::Setup(format!("{} was not run", self.name)));
        }
        self.agree()
    }

    /// What somebody has to agree to, where no terminal asks them.
    pub fn what(&self) -> &str {
        &self.what
    }

    /// Remembers a yes.
    pub fn agree(self) -> Result<()> {
        let (store, mut agreed) = agreed()?;
        agreed.checksums.extend(self.checksums);
        write(&store, &agreed)
    }
}

/// Forgets that somebody agreed to run it.
pub fn take_back(named: &Named<'_>) -> Result<()> {
    let (store, mut agreed) = agreed()?;
    let checksum = hash(named.content);
    agreed.checksums.retain(|known| *known != checksum);
    write(&store, &agreed)
}

/// What was agreed to on this computer, and where that is written.
fn agreed() -> Result<(PathBuf, Agreed)> {
    let store = store().ok_or_else(|| Error::Setup("there is no home directory to remember what you agreed to".into()))?;
    let agreed = fs::read(&store).ok().and_then(|text| serde_json::from_slice(&text).ok()).unwrap_or_default();
    Ok((store, agreed))
}

/// Makes sure that the user agreed to run it, asking if there is someone to ask.
pub fn agree(named: &Named<'_>) -> Result<()> {
    agree_to_all(slice::from_ref(named))
}

/// The same for several at once, with one question.
pub fn agree_to_all(all: &[Named<'_>]) -> Result<()> {
    let mut asked: Option<Question> = None;
    for named in all {
        match (check(named, env::var_os("CI").is_some()), &mut asked) {
            (Err(Error::Asks(question)), Some(asked)) => {
                asked.name += &format!(", {}", question.name);
                asked.checksums.extend(question.checksums);
                asked.what += &format!("\n  {}", question.what);
            }
            (Err(Error::Asks(question)), None) => asked = Some(question),
            (checked, _) => checked?,
        }
    }
    asked.map_or(Ok(()), Question::ask)
}

/// Whether it may run: it was agreed to on this computer, or is in the lock file where nobody can be asked.
pub fn check(named: &Named<'_>, goes_by_lock: bool) -> Result<()> {
    let checksum = hash(named.content);
    let known = locked(named.by, named.name);
    if goes_by_lock {
        return match known {
            Some(known) if known == checksum => Ok(()),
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
    if agreed()?.1.checksums.contains(&checksum) {
        return Ok(());
    }
    let has_changed =
        if known.is_some_and(|known| known != checksum) { ", which is not the version in the lock file" } else { "" };
    let what = format!("{} names a program of its own{has_changed}:\n\n    {}\n", named.by.display(), named.name);
    Err(Error::Asks(Question { name: named.name.to_owned(), checksums: vec![checksum], what }))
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
