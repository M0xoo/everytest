//! The files of a project, on both sides.

use std::{
    collections::{HashMap, HashSet},
    fs::{self, File},
    io::{self, Cursor, Read, Seek, SeekFrom, Write},
    path::{Component, Path, PathBuf},
    process::{Command, Stdio},
    sync::atomic::{AtomicUsize, Ordering},
    time::SystemTime,
};

use everytest_engine::{Error, Result, is_script, record_of};
use everytest_protocol::{event::RUNS, program};
use flate2::{Compression, read::ZlibDecoder, write::ZlibEncoder};
use sha2::{Digest, Sha256};

use crate::{
    as_text, hash,
    wire::{Entry, Kind, Left, Result as Found},
};

/// What is ignored stays so in upper and lower case, whatever the disk says.
const ANY_CASE: [&str; 2] = ["-c", "core.ignorecase=true"];
/// How much of a file travels at once.
const PIECE: u64 = 4 << 20;
/// No file that arrives may be larger: a machine could fill the disk.
const LARGEST: u64 = 8 << 30;
/// Up to this length the paths in a text are changed.
const LONGEST_TEXT: u64 = 512 << 20;
/// Folders that are never a part of a project.
const NEVER: &[&str] = &[".git", "node_modules"];

/// What is sent, and what is not.
pub struct Listing {
    pub entries: Vec<Entry>,
    /// Files that look like secrets and are not in Git.
    pub secrets: Vec<String>,
    /// Files whose names are no text, as they look without the odd bytes.
    pub unnamed: Vec<String>,
}

/// The folder a project is in: that of its repository, if it has one.
pub fn root(directory: &Path) -> PathBuf {
    let top = git(directory, &["rev-parse", "--show-toplevel"]).ok().and_then(|text| Some(PathBuf::from(text.lines().next()?)));
    top.and_then(|top| top.canonicalize().ok()).unwrap_or_else(|| directory.to_owned())
}

/// Where the repository comes from, without the name and the password in it.
pub fn address(root: &Path) -> Option<String> {
    let address = git(root, &["remote", "get-url", "origin"]).ok()?.trim().to_owned();
    let Some((scheme, rest)) = address.split_once("://") else { return Some(address) };
    let host = rest.find('/').unwrap_or(rest.len());
    Some(format!("{scheme}://{}", &rest[rest[..host].rfind('@').map_or(0, |at| at + 1)..]))
}

fn git(directory: &Path, arguments: &[&str]) -> io::Result<String> {
    let output = program::output_blocking(Command::new("git").arg("-C").arg(directory).args(arguments));
    let output = output.map_err(|error| io::Error::other(format!("cannot run `git`: {error}")))?;
    if !output.status.success() {
        return Err(io::Error::other(String::from_utf8_lossy(&output.stderr).trim().replace('\n', "\n    ")));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// Lists what is in the project: with Git, what is not ignored, and without it, everything.
pub fn list(root: &Path) -> Result<Listing> {
    let mut paths = Vec::new();
    let mut secrets = Vec::new();
    let mut kinds = HashMap::new();
    if root.ancestors().any(|folder| folder.join(".git").exists()) {
        // Without Git nobody knows what it ignores, and that may be a secret.
        collect(root, "", &mut paths, &mut secrets, &mut kinds).map_err(|error| {
            Error::Setup(format!(
                "nothing was sent, as Git does not say which files of {} it ignores:\n\n    {error}",
                root.display()
            ))
        })?;
    } else {
        paths = walk(root, None);
        paths.retain(|path| !path.starts_with("test-results/"));
        secrets.extend(paths.extract_if(.., |path| is_secret(path)));
    }
    // What EveryTest keeps for itself, each computer has its own.
    paths.retain(|path| !is_own(path));
    paths.sort_unstable();
    paths.dedup();
    let unnamed = paths.extract_if(.., |path| path.contains(char::REPLACEMENT_CHARACTER)).collect();
    // One that is still in Git but no longer there is simply left out.
    let read = |path: String| {
        let context = format!("cannot read {path} on this computer, so nothing was sent");
        entry(root, path).map_err(|source| Error::Io { context, source }).transpose()
    };
    let mut entries = paths.into_iter().filter_map(read).collect::<Result<Vec<_>>>()?;
    for entry in entries.iter_mut().filter(|entry| entry.kind == Kind::File) {
        entry.kind = kinds.get(&entry.path).copied().unwrap_or(Kind::File);
    }
    Ok(Listing { entries, secrets, unnamed })
}

/// Lists a repository and those inside of it. `kinds` gets what Git knows of a file and the disk does not say, as on Windows.
fn collect(
    root: &Path,
    folder: &str,
    paths: &mut Vec<String>,
    secrets: &mut Vec<String>,
    kinds: &mut HashMap<String, Kind>,
) -> io::Result<()> {
    let here = root.join(folder);
    let staged = git(&here, &["ls-files", "-z", "--stage"])?;
    let is_off = |setting| git(&here, &["config", "--type=bool", setting]).is_ok_and(|value| value.trim() == "false");
    let (programs, links) = (is_off("core.fileMode"), is_off("core.symlinks"));
    let mut known = Vec::new();
    for (about, name) in staged.split('\0').filter_map(|line| line.split_once('\t')) {
        let path = format!("{folder}{name}");
        if programs && about.starts_with("100755") {
            kinds.insert(path.clone(), Kind::Program);
        } else if links && about.starts_with("120000") {
            kinds.insert(path.clone(), Kind::Link);
        }
        known.push(path);
    }
    let new = git(&here, &["ls-files", "-z", "--others", "--exclude-standard"])?;
    let named =
        |text: &str| text.split('\0').filter(|name| !name.is_empty()).map(|name| format!("{folder}{name}")).collect::<Vec<_>>();
    let (hidden, new): (Vec<_>, Vec<_>) = named(&new).into_iter().partition(|path| is_secret(path));
    secrets.extend(hidden);
    for path in known.into_iter().chain(new) {
        let full = root.join(&path);
        if full.is_dir() && !full.is_symlink() {
            // Git names another repository, and not what is in it.
            if full.join(".git").exists() {
                let inner = format!("{}/", path.trim_end_matches('/'));
                collect(root, &inner, paths, secrets, kinds)?;
            }
        } else {
            paths.push(path);
        }
    }
    Ok(())
}

fn is_secret(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    let is_example = [".example", ".sample", ".template", ".dist"].iter().any(|end| name.ends_with(end));
    let is_environment = [".env", ".envrc", ".netrc", ".npmrc"].contains(&name) || name.starts_with(".env.");
    (is_environment && !is_example)
        || [".pem", ".key", ".crt", ".cer", ".p12", ".pfx", ".jks", ".keystore"].iter().any(|end| name.ends_with(end))
        || ["id_rsa", "id_dsa", "id_ecdsa", "id_ed25519"].iter().any(|start| name.starts_with(start))
}

/// The files under `root`, or only those written since then.
fn walk(root: &Path, since: Option<SystemTime>) -> Vec<String> {
    let mut found = Vec::new();
    let mut folders = vec![String::new()];
    while let Some(folder) = folders.pop() {
        for item in fs::read_dir(root.join(&folder)).into_iter().flatten().flatten() {
            let (Ok(name), Ok(kind)) = (item.file_name().into_string(), item.file_type()) else { continue };
            let path = format!("{folder}{name}");
            if kind.is_dir() {
                if !NEVER.contains(&name.as_str()) {
                    folders.push(path + "/");
                }
            } else if since.is_none_or(|since| item.metadata().and_then(|about| about.modified()).is_ok_and(|at| at >= since)) {
                found.push(path);
            }
        }
    }
    found
}

/// What a path holds; `None` if there is nothing that could be sent.
pub fn entry(root: &Path, path: String) -> io::Result<Option<Entry>> {
    let full = root.join(&path);
    let about = match fs::symlink_metadata(&full) {
        Ok(about) => about,
        Err(error) if matches!(error.kind(), io::ErrorKind::NotFound | io::ErrorKind::NotADirectory) => return Ok(None),
        Err(error) => return Err(error),
    };
    let (kind, hash) = if about.is_symlink() {
        (Kind::Link, hash(&target_of(&full)?))
    } else if about.is_file() {
        (if is_program(&about) { Kind::Program } else { Kind::File }, hash_of(&mut File::open(&full)?)?)
    } else {
        return Ok(None);
    };
    Ok(Some(Entry { path, hash, kind }))
}

/// The kind for a file that takes the place of this one.
pub fn kind_here(full: &Path) -> Kind {
    if full.symlink_metadata().is_ok_and(|about| about.is_file() && is_program(&about)) { Kind::Program } else { Kind::File }
}

fn target_of(link: &Path) -> io::Result<Vec<u8>> {
    Ok(fs::read_link(link)?.to_string_lossy().replace('\\', "/").into_bytes())
}

#[cfg(unix)]
fn is_program(about: &fs::Metadata) -> bool {
    std::os::unix::fs::PermissionsExt::mode(&about.permissions()) & 0o100 != 0
}

#[cfg(windows)]
fn is_program(_about: &fs::Metadata) -> bool {
    false
}

fn hash_of(content: &mut impl Read) -> io::Result<String> {
    let mut hasher = Sha256::new();
    let mut piece = vec![0; 64 << 10];
    loop {
        match content.read(&mut piece)? {
            0 => return Ok(as_text(&hasher.finalize())),
            count => hasher.update(&piece[..count]),
        }
    }
}

/// What is in a file or link, a piece at a time and each compressed, as a file may be larger than the memory.
pub struct Pieces {
    content: Box<dyn Read + Send>,
}

impl Pieces {
    pub fn of(root: &Path, path: &str) -> io::Result<Self> {
        Self::after(root, path, 0)
    }

    /// Without the first `from` bytes.
    pub fn after(root: &Path, path: &str, from: u64) -> io::Result<Self> {
        let full = root.join(path);
        if full.is_symlink() {
            let mut content = Cursor::new(target_of(&full)?);
            content.set_position(from);
            return Ok(Self { content: Box::new(content) });
        }
        let mut content = File::open(full)?;
        content.seek(SeekFrom::Start(from))?;
        Ok(Self { content: Box::new(content) })
    }

    /// The next piece, and whether more follow.
    pub fn next(&mut self) -> io::Result<(Vec<u8>, bool)> {
        let mut encoder = ZlibEncoder::new(Vec::new(), Compression::fast());
        let read = io::copy(&mut self.content.by_ref().take(PIECE), &mut encoder)?;
        Ok((encoder.finish()?, read == PIECE))
    }
}

/// Where something from the other side may be written: inside of `root`, not through a link, and not into Git.
pub fn place(root: &Path, path: &str) -> io::Result<PathBuf> {
    let refused = || io::Error::other(format!("{path} is not a path inside of the project"));
    let parts = Path::new(path).components().map(|part| match part {
        Component::Normal(name) if !is_git(&name.to_string_lossy()) => Some(name),
        _ => None,
    });
    let parts: Vec<_> = parts.collect::<Option<_>>().ok_or_else(refused)?;
    // Another way to write a path would pass for another file.
    let is_plain = parts.iter().map(|name| name.to_string_lossy()).collect::<Vec<_>>().join("/") == path;
    if !is_plain || cfg!(windows) && path.contains(':') {
        return Err(refused());
    }
    let Some((name, folders)) = parts.split_last() else { return Err(refused()) };
    let mut full = root.to_owned();
    for folder in folders {
        full.push(folder);
        if full.is_symlink() {
            return Err(refused());
        }
    }
    Ok(full.join(name))
}

/// Whether some file system takes this name for `.git`.
fn is_git(name: &str) -> bool {
    let is_unseen =
        |c: &char| matches!(c, '\u{200c}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{206a}'..='\u{206f}' | '\u{feff}');
    let name: String = name.chars().take_while(|c| *c != ':').filter(|c| !is_unseen(c)).collect();
    let name = name.trim_end_matches(['.', ' ']);
    name.eq_ignore_ascii_case(".git") || name.eq_ignore_ascii_case("git~1")
}

/// A file that arrives beside its place, so that nobody finds half of it. It is gone if it is never put there.
pub struct Draft {
    file: File,
    at: PathBuf,
    full: PathBuf,
    size: u64,
}

impl Draft {
    pub fn new(root: &Path, path: &str) -> io::Result<Self> {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let full = place(root, path)?;
        if let Some(folder) = full.parent() {
            fs::create_dir_all(folder)?;
        }
        // Two runs may write the same file at once.
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default();
        let name = hash(format!("{} {now:?} {}", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed)).as_bytes());
        let mut at = full.clone().into_os_string();
        at.push(format!(".{}.everytest-draft", &name[..16]));
        let at = PathBuf::from(at);
        let file = File::options().read(true).write(true).create_new(true).open(&at)?;
        Ok(Self { file, at, full, size: 0 })
    }

    /// Adds a piece as [`Pieces`] makes them.
    pub fn add(&mut self, piece: &[u8]) -> io::Result<()> {
        let mut content = ZlibDecoder::new(piece).take(PIECE + 1);
        let written = io::copy(&mut content, &mut self.file)?;
        self.size += written;
        if written > PIECE || self.size > LARGEST {
            return Err(io::Error::other("it is larger than any file may be"));
        }
        Ok(())
    }

    /// Adds what is not compressed.
    pub fn write(&mut self, content: &[u8]) -> io::Result<()> {
        self.size += content.len() as u64;
        self.file.write_all(content)
    }

    pub fn size(&self) -> u64 {
        self.size
    }

    /// Changes the text in it, unless it is none, or too long for the memory.
    pub fn rewrite(&mut self, change: impl Fn(&str) -> String) -> io::Result<()> {
        if self.size > LONGEST_TEXT {
            return Ok(());
        }
        if let Ok(text) = String::from_utf8(self.content()?) {
            self.file.set_len(0)?;
            self.file.rewind()?;
            self.file.write_all(change(&text).as_bytes())?;
        }
        Ok(())
    }

    pub fn hash(&mut self) -> io::Result<String> {
        self.file.rewind()?;
        hash_of(&mut self.file)
    }

    fn content(&mut self) -> io::Result<Vec<u8>> {
        let mut content = Vec::new();
        self.file.rewind()?;
        self.file.read_to_end(&mut content)?;
        Ok(content)
    }

    /// Puts it where it belongs.
    pub fn put(mut self, kind: Kind) -> io::Result<()> {
        if kind == Kind::Link {
            let target = self.content()?;
            let _ = fs::remove_file(&self.full);
            return link(&String::from_utf8_lossy(&target), &self.full);
        }
        set_program(&self.at, kind == Kind::Program)?;
        fs::rename(&self.at, &self.full)
    }
}

impl Drop for Draft {
    fn drop(&mut self) {
        // After it was put in its place there is nothing here.
        let _ = fs::remove_file(&self.at);
    }
}

#[cfg(unix)]
fn link(target: &str, at: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(target, at)
}

#[cfg(windows)]
fn link(target: &str, at: &Path) -> io::Result<()> {
    let target = target.replace('/', "\\");
    let is_folder = at.parent().is_some_and(|folder| folder.join(&target).is_dir());
    if is_folder { std::os::windows::fs::symlink_dir(target, at) } else { std::os::windows::fs::symlink_file(target, at) }
}

#[cfg(unix)]
fn set_program(file: &Path, is_program: bool) -> io::Result<()> {
    let mode = if is_program { 0o755 } else { 0o644 };
    fs::set_permissions(file, std::os::unix::fs::PermissionsExt::from_mode(mode))
}

#[cfg(windows)]
fn set_program(_file: &Path, _is_program: bool) -> io::Result<()> {
    Ok(())
}

/// Whether nothing from the other side may be written here, whatever Git says, unless it was sent.
pub fn is_private(path: &str) -> bool {
    let path = path.to_lowercase();
    path.split('/').any(|name| NEVER.contains(&name)) || is_own(&path) || is_secret(&path)
}

/// Whether a path, as far as it is there, has the names that the disk has. Most disks of a Mac and of Windows take others too.
pub fn is_as_named(full: &Path) -> bool {
    let there = full.ancestors().find(|path| path.symlink_metadata().is_ok());
    there.is_none_or(|there| there.is_symlink() || there.canonicalize().is_ok_and(|real| real == there))
}

/// Whether EveryTest keeps this for itself.
fn is_own(path: &str) -> bool {
    path.split('/').any(|name| name == ".everytest")
}

/// Deletes what was sent before and is no longer there, and answers which of `entries` are missing or different.
pub fn compare(root: &Path, before: &[Entry], entries: &[Entry]) -> io::Result<Vec<usize>> {
    fs::create_dir_all(root)?;
    let now: HashSet<&str> = entries.iter().map(|entry| entry.path.as_str()).collect();
    for gone in before.iter().filter(|entry| !now.contains(entry.path.as_str())) {
        let Ok(full) = place(root, &gone.path) else { continue };
        let _ = fs::remove_file(&full);
        // Folders go with the last file in them.
        let folders = full.ancestors().skip(1).take_while(|folder| *folder != root);
        let _ = folders.map(fs::remove_dir).take_while(io::Result::is_ok).count();
    }
    let differs = |wanted: &Entry| {
        let there = entry(root, wanted.path.clone()).ok().flatten();
        there.is_none_or(|there| there.hash != wanted.hash || (cfg!(unix) && there.kind != wanted.kind))
    };
    Ok(entries.iter().enumerate().filter(|(_, wanted)| differs(wanted)).map(|(index, _)| index).collect())
}

/// What a run left: files written since it began that are not as they were sent. Those that a setup
/// `made` stay there.
pub fn left(root: &Path, sent: &[Entry], since: SystemTime, leaves: &[PathBuf], made: &HashSet<PathBuf>) -> Vec<Found> {
    let sent: HashMap<&str, &Entry> = sent.iter().map(|entry| (entry.path.as_str(), entry)).collect();
    let mut paths = walk(root, Some(since));
    // A test that waited carries on in the record of the run before, and all of that is needed.
    let records: HashSet<String> = paths.iter().filter_map(|path| record(path).map(|(folder, _)| folder.to_owned())).collect();
    paths.retain(|path| record(path).is_none());
    for folder in records {
        paths.extend(walk(&root.join(&folder), None).into_iter().map(|file| format!("{folder}/{file}")));
    }
    let found = paths.into_iter().filter_map(|path| {
        let now = entry(root, path).ok().flatten().filter(|entry| entry.kind != Kind::Link)?;
        if sent.get(now.path.as_str()).is_some_and(|was| was.hash == now.hash) {
            return None;
        }
        let left = if record(&now.path).is_some() { Left::Record } else { kind_of(&root.join(&now.path), leaves) };
        if left == Left::Changed
            && (is_own(&now.path) || !sent.contains_key(now.path.as_str()) && made.contains(&root.join(&now.path)))
        {
            return None;
        }
        Some(Found { path: now.path, hash: now.hash, left })
    });
    found.collect()
}

/// The folder with what is kept of a run, and the file in it that this path means.
pub fn record(path: &str) -> Option<(&str, &str)> {
    let at = format!("/{path}").find(&format!("/{RUNS}/"))? + RUNS.len() + 1;
    let name = record_of(Path::new(&path[at..]))?;
    let end = at + name.len();
    Some((&path[..end], &path[end + 1..]))
}

/// What a file is to a run that leaves something in these places.
pub fn kind_of(file: &Path, leaves: &[PathBuf]) -> Left {
    if leaves.iter().any(|leaf| leaf == file) {
        Left::Report
    } else if leaves.iter().any(|folder| file.starts_with(folder)) {
        Left::Artifact
    } else {
        Left::Changed
    }
}

/// Those of `paths` that Git ignores.
pub fn ignored(root: &Path, paths: &[&str]) -> HashSet<String> {
    if paths.is_empty() || git(root, &["rev-parse"]).is_err() {
        return HashSet::new();
    }
    if let Some(ignored) = ignored_at_once(root, paths) {
        return ignored;
    }
    // One path in a repository within this one, and Git answers for none. What it cannot tell counts as ignored.
    let is_ignored = |path: &&&str| {
        let full = root.join(path);
        let folder = full.ancestors().skip(1).find(|folder| folder.is_dir()).unwrap_or(root);
        let asked = program::output_blocking(
            Command::new("git").arg("-C").arg(folder).args(ANY_CASE).args(["check-ignore", "-q", "--"]).arg(&full),
        );
        !asked.is_ok_and(|output| output.status.code() == Some(1))
    };
    paths.iter().filter(is_ignored).map(|path| (*path).to_owned()).collect()
}

/// `None` if Git refuses to answer.
fn ignored_at_once(root: &Path, paths: &[&str]) -> Option<HashSet<String>> {
    let mut command = Command::new("git");
    command.arg("-C").arg(root).args(ANY_CASE).args(["check-ignore", "-z", "--stdin"]);
    let mut process = command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let given = paths.join("\0");
    if let Some(mut input) = process.stdin.take() {
        std::thread::spawn(move || input.write_all(given.as_bytes()));
    }
    let output =
        program::wait_with_output_blocking(process).ok().filter(|output| matches!(output.status.code(), Some(0 | 1)))?.stdout;
    Some(String::from_utf8_lossy(&output).split('\0').filter(|path| !path.is_empty()).map(ToOwned::to_owned).collect())
}

/// Files and folders that are here and stay here, as Git ignores them.
pub fn stays(root: &Path) -> Vec<String> {
    let text = git(root, &["ls-files", "-z", "--others", "--ignored", "--exclude-standard", "--directory"]);
    text.unwrap_or_default().split('\0').filter(|path| !path.is_empty()).map(ToOwned::to_owned).collect()
}

/// Scripts among them, which may be tests.
pub fn scripts_that_stay(root: &Path) -> Vec<PathBuf> {
    let below = |folder: &str| walk(&root.join(folder), None).into_iter().map(|path| format!("{folder}{path}")).collect();
    let paths = stays(root).into_iter().filter(|path| !path.split('/').any(|name| NEVER.contains(&name)));
    let files = paths.flat_map(|path| if path.ends_with('/') { below(&path) } else { vec![path] });
    files.map(|path| root.join(path)).filter(|path| is_script(path)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(root: &Path, path: &str, kind: Kind, content: &[u8]) -> io::Result<()> {
        let mut draft = Draft::new(root, path)?;
        draft.file.write_all(content)?;
        draft.put(kind)
    }

    #[test]
    fn knows_what_is_kept_of_a_run() {
        let run = ".everytest/runs/0000000000007-ab";
        assert_eq!(record(&format!("{run}/events.jsonl")), Some((run, "events.jsonl")));
        let inside = format!("shop/{run}");
        assert_eq!(record(&format!("{inside}/sources/tests/a.ts.txt")), Some((inside.as_str(), "sources/tests/a.ts.txt")));
        for other in
            [run, ".everytest/runs/.gitignore", ".everytest/runs/mine/events.jsonl", "a.everytest/runs/0000000000007-ab/x"]
        {
            assert_eq!(record(other), None);
        }
    }

    #[test]
    fn carries_a_file_in_pieces() {
        let root = std::env::temp_dir().join(format!("everytest-pieces-{}", std::process::id()));
        for size in [0, 10, PIECE, 2 * PIECE + 1] {
            write(&root, "from", Kind::Program, &vec![7; size as usize]).unwrap();
            let (mut pieces, mut draft) = (Pieces::of(&root, "from").unwrap(), Draft::new(&root, "to").unwrap());
            loop {
                let (piece, is_more) = pieces.next().unwrap();
                draft.add(&piece).unwrap();
                if !is_more {
                    break;
                }
            }
            assert_eq!(draft.size(), size);
            let mut rest = Draft::new(&root, "rest").unwrap();
            rest.add(&Pieces::after(&root, "from", size.saturating_sub(3)).unwrap().next().unwrap().0).unwrap();
            assert_eq!(rest.size(), size.min(3));
            drop(rest);
            draft.put(Kind::File).unwrap();
            assert_eq!(fs::metadata(root.join("to")).unwrap().len(), size);
        }
        // A small piece that says it is much more, and one that never got its place.
        let mut bomb = ZlibEncoder::new(Vec::new(), Compression::fast());
        io::copy(&mut io::repeat(0).take(PIECE * 3), &mut bomb).unwrap();
        assert!(Draft::new(&root, "to").unwrap().add(&bomb.finish().unwrap()).is_err());
        assert_eq!(fs::read_dir(&root).unwrap().count(), 2);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn writes_only_inside_of_the_project() {
        let root = std::env::temp_dir().join(format!("everytest-files-{}", std::process::id()));
        fs::create_dir_all(root.join("in")).unwrap();
        for path in [
            "../out",
            "/etc/passwd",
            "",
            "in/../../out",
            ".git/hooks/pre-commit",
            "in/.GIT/config",
            ".git./x",
            "git~1/x",
            "in//a",
            "in/./a",
            "./a",
            "in/a/",
        ] {
            assert!(write(&root, path, Kind::File, b"x").is_err(), "{path}");
        }
        #[cfg(unix)]
        {
            write(&root, "elsewhere", Kind::Link, b"/tmp").unwrap();
            assert!(write(&root, "elsewhere/x", Kind::File, b"x").is_err());
        }
        write(&root, "in/a", Kind::File, b"x").unwrap();
        assert_eq!(fs::read(root.join("in/a")).unwrap(), b"x");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn two_can_write_a_file_at_once() {
        let root = std::env::temp_dir().join(format!("everytest-at-once-{}", std::process::id()));
        let write_often = || (0..500).try_for_each(|_| write(&root, "a", Kind::File, b"x"));
        std::thread::scope(|scope| {
            let writers = [scope.spawn(write_often), scope.spawn(write_often)];
            writers.into_iter().for_each(|writer| writer.join().unwrap().unwrap());
        });
        assert_eq!(fs::read_dir(&root).unwrap().count(), 1);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn knows_what_nobody_else_may_write() {
        let closed = ["node_modules/a.js", "a/NODE_MODULES/b.js", ".npmrc", "a/.EnvRC", ".everytest/setup/note"];
        assert!(closed.iter().all(|path| is_private(path)));
        assert!(!["test-results/a.txt", "a.spec.ts-snapshots/b.png", ".env.example"].iter().any(|path| is_private(path)));
    }

    #[test]
    fn knows_secrets_by_their_names() {
        let secret =
            [".env", "a/.env.local", "tls/server.key", "id_ed25519", ".envrc", ".npmrc", "id_ecdsa", "a.p12", "tls/a.crt"];
        let open = [".env.example", "env.ts", "keys.ts", "environment"];
        assert!(secret.iter().all(|path| is_secret(path)));
        assert!(!open.iter().any(|path| is_secret(path)));
    }

    #[test]
    fn sends_nothing_that_git_ignores_whatever_git_says() {
        let root = std::env::temp_dir().join(format!("everytest-ignored-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let root = root.canonicalize().unwrap();
        for (path, content) in [(".gitignore", "local.json"), ("local.json", "secret"), ("a.txt", "1")] {
            write(&root, path, Kind::File, content.as_bytes()).unwrap();
        }
        git(&root, &["init", "-q"]).unwrap();
        // As committed on a system whose names are bytes.
        let mut index = Command::new("git")
            .arg("-C")
            .arg(&root)
            .args(["update-index", "--index-info"])
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        index.stdin.take().unwrap().write_all(b"100644 e69de29bb2d1d6434b8b29ae775ad8c2e48c5391\tcaf\xe9.txt\n").unwrap();
        assert!(index.wait().unwrap().success());
        let listing = list(&root).unwrap();
        assert_eq!(listing.entries.iter().map(|entry| &entry.path).collect::<Vec<_>>(), [".gitignore", "a.txt"]);
        assert_eq!(listing.unnamed, ["caf\u{FFFD}.txt"]);
        // As when Git does not trust the folder.
        fs::write(root.join(".git/config"), "[broken").unwrap();
        let problem = list(&root).err().unwrap().to_string();
        assert!(problem.contains("nothing was sent") && problem.contains("config"), "{problem}");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn takes_from_git_what_the_disk_does_not_say() {
        let root = std::env::temp_dir().join(format!("everytest-kinds-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let root = root.canonicalize().unwrap();
        for (path, content) in [("a.txt", "1"), ("link", "a.txt"), ("new.sh", "2"), ("run.sh", "3")] {
            write(&root, path, Kind::File, content.as_bytes()).unwrap();
        }
        git(&root, &["init", "-q"]).unwrap();
        git(&root, &["add", "a.txt", "link", "run.sh"]).unwrap();
        for (mode, path) in [("100755", "run.sh"), ("120000", "link")] {
            let object = git(&root, &["hash-object", path]).unwrap();
            git(&root, &["update-index", "--cacheinfo", &format!("{mode},{},{path}", object.trim())]).unwrap();
        }
        let kinds = |on_disk: &str| {
            for setting in ["core.fileMode", "core.symlinks"] {
                git(&root, &["config", setting, on_disk]).unwrap();
            }
            list(&root).unwrap().entries.into_iter().map(|entry| entry.kind).collect::<Vec<_>>()
        };
        assert_eq!(kinds("true"), [Kind::File; 4]);
        // As Git sets it on Windows.
        assert_eq!(kinds("false"), [Kind::File, Kind::Link, Kind::File, Kind::Program]);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn sends_what_changed_and_removes_what_is_gone() {
        let base = std::env::temp_dir().join(format!("everytest-compare-{}", std::process::id()));
        let (here, there) = (base.join("here"), base.join("there"));
        for (path, content) in [("a", "1"), ("b/c", "2"), ("b/d", "3")] {
            write(&here, path, Kind::File, content.as_bytes()).unwrap();
        }
        let listed = || list(&here).unwrap().entries;
        let first = listed();
        let send = |before: &[Entry], now: &[Entry]| {
            let wanted = compare(&there, before, now).unwrap();
            for entry in wanted.iter().map(|index| &now[*index]) {
                let mut draft = Draft::new(&there, &entry.path).unwrap();
                draft.add(&Pieces::of(&here, &entry.path).unwrap().next().unwrap().0).unwrap();
                draft.put(entry.kind).unwrap();
            }
            wanted.len()
        };
        assert_eq!(send(&[], &first), 3);
        assert_eq!(send(&first, &first), 0);
        // Left by a run, and not ours to remove.
        fs::create_dir_all(there.join("node_modules")).unwrap();
        fs::remove_dir_all(here.join("b")).unwrap();
        fs::write(here.join("a"), "4").unwrap();
        let second = listed();
        assert_eq!(send(&first, &second), 1);
        assert_eq!(list(&there).unwrap().entries, second);
        assert!(!there.join("b").exists() && there.join("node_modules").exists());
        fs::remove_dir_all(base).unwrap();
    }
}
