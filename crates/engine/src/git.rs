//! What Git knows about the project: read from its files, as its processes take longer than a few small tests do.

use std::{
    env,
    fs::{self, File},
    io::{self, BufReader, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
};

use everytest_protocol::program;
use flate2::read::ZlibDecoder;
use tokio::process::Command;

/// With these, Git looks elsewhere or is told otherwise.
const ELSEWHERE: &[&str] = &["GIT_DIR", "GIT_WORK_TREE", "GIT_COMMON_DIR", "GIT_OBJECT_DIRECTORY", "GIT_CEILING_DIRECTORIES"];

#[derive(Debug, Default, PartialEq)]
pub struct Checkout {
    /// Where the project is in its repository.
    pub folder: String,
    pub branch: Option<String>,
    pub commit: Option<String>,
    /// The first line of what the commit says.
    pub message: Option<String>,
    pub remote: Option<String>,
}

pub async fn checkout(root: &Path) -> Checkout {
    match read(root) {
        Some(read) => read,
        None => ask(root).await,
    }
}

/// None if there is anything here that only Git itself can tell.
fn read(root: &Path) -> Option<Checkout> {
    if ELSEWHERE.iter().any(|name| env::var_os(name).is_some()) {
        return None;
    }
    let root = fs::canonicalize(root).ok()?;
    let top = root.ancestors().find(|folder| folder.join(".git").exists())?;
    let (own, common) = places(top)?;
    let folder: Vec<_> = root.strip_prefix(top).ok()?.iter().map(|part| part.to_string_lossy()).collect();
    let remote = remote(&fs::read_to_string(common.join("config")).ok()?, &common)?;
    let head = fs::read_to_string(own.join("HEAD")).ok()?;
    let (branch, commit) = match head.trim_end().strip_prefix("ref: ") {
        Some(name) => (Some(name.strip_prefix("refs/heads/")?.to_owned()), commit_of(&common, name)?),
        None => (None, head.trim_end().to_owned()),
    };
    let id = id(&commit)?;
    let said = loose(&common, &commit).or_else(|| packed(&common, &id))?;
    Some(Checkout { folder: folder.join("/"), branch, commit: Some(commit), message: subject(&said)?, remote })
}

/// The folder of this checkout, and the one it shares with the other worktrees of its repository.
fn places(top: &Path) -> Option<(PathBuf, PathBuf)> {
    let git = top.join(".git");
    if git.is_dir() {
        return Some((git.clone(), git));
    }
    let own = top.join(fs::read_to_string(git).ok()?.strip_prefix("gitdir: ")?.trim_end());
    let common = match fs::read_to_string(own.join("commondir")) {
        Ok(common) => own.join(common.trim_end()),
        Err(_) => own.clone(),
    };
    Some((own, common))
}

/// The address of `origin` in this configuration in `folder`, if it is clear what that is.
#[expect(clippy::option_option, reason = "there may be none, or Git has to say")]
fn remote(config: &str, folder: &Path) -> Option<Option<String>> {
    let (mut is_origin, mut is_include, mut found) = (false, false, None);
    for line in config.lines().map(str::trim) {
        if line.starts_with('[') {
            let lower = line.to_ascii_lowercase();
            // They change where things are and how they are written.
            if lower.starts_with("[extensions") || !line.ends_with(']') {
                return None;
            }
            is_origin = line == "[remote \"origin\"]";
            is_include = lower.starts_with("[include");
        } else if let Some((key, value)) = line.split_once('=') {
            if key.trim().eq_ignore_ascii_case("worktree") || line.ends_with('\\') {
                return None;
            }
            let (key, value) = (key.trim().to_ascii_lowercase(), value.trim());
            let (is_address, is_file) = (is_origin && key == "url", is_include && key == "path");
            if (is_address || is_file) && value.contains(['"', '\\', '#', ';']) {
                return None;
            }
            if is_address {
                found = Some(value.to_owned());
            }
            // A service keeps its password in such a file. One that is not there counts for nothing.
            if is_file {
                let other = fs::read_to_string(folder.join(value)).unwrap_or_default().to_ascii_lowercase();
                if value.starts_with('~')
                    || ["[remote", "[include", "[extensions", "worktree"].iter().any(|said| other.contains(said))
                {
                    return None;
                }
            }
        }
    }
    Some(found)
}

fn commit_of(common: &Path, name: &str) -> Option<String> {
    if let Ok(commit) = fs::read_to_string(common.join(name)) {
        return Some(commit.trim_end().to_owned());
    }
    let packed = fs::read_to_string(common.join("packed-refs")).ok()?;
    packed.lines().filter_map(|line| line.split_once(' ')).find(|(_, other)| *other == name).map(|(commit, _)| commit.to_owned())
}

fn id(commit: &str) -> Option<[u8; 20]> {
    if commit.len() != 40 || !commit.is_ascii() {
        return None;
    }
    let mut id = [0; 20];
    for (i, byte) in id.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&commit[2 * i..2 * i + 2], 16).ok()?;
    }
    Some(id)
}

/// A commit in a file of its own.
fn loose(common: &Path, commit: &str) -> Option<Vec<u8>> {
    let file = File::open(common.join("objects").join(&commit[..2]).join(&commit[2..])).ok()?;
    let mut object = Vec::new();
    ZlibDecoder::new(BufReader::new(file)).read_to_end(&mut object).ok()?;
    let start = object.iter().position(|byte| *byte == 0)?;
    object.starts_with(b"commit ").then(|| object.split_off(start + 1))
}

/// A commit in one of the packs, unless it is there as what differs from another.
fn packed(common: &Path, id: &[u8; 20]) -> Option<Vec<u8>> {
    const COMMIT: u8 = 1;
    for entry in fs::read_dir(common.join("objects/pack")).ok()?.flatten() {
        let index = entry.path();
        if index.extension().is_none_or(|kind| kind != "idx") {
            continue;
        }
        let Some(offset) = place_in(&mut File::open(&index).ok()?, id).ok()? else { continue };
        let mut pack = File::open(index.with_extension("pack")).ok()?;
        pack.seek(SeekFrom::Start(offset)).ok()?;
        let mut pack = BufReader::new(pack);
        let mut byte = [0];
        pack.read_exact(&mut byte).ok()?;
        if byte[0] >> 4 & 0b111 != COMMIT {
            return None;
        }
        while byte[0] & 0x80 != 0 {
            pack.read_exact(&mut byte).ok()?;
        }
        let mut commit = Vec::new();
        ZlibDecoder::new(pack).read_to_end(&mut commit).ok()?;
        return Some(commit);
    }
    None
}

/// Where in its pack an object is, by the index of that pack.
fn place_in(index: &mut File, id: &[u8; 20]) -> io::Result<Option<u64>> {
    const COUNTS: u64 = 8;
    const IDS: u64 = COUNTS + 256 * 4;
    let mut start = [0; 8];
    index.read_exact(&mut start)?;
    if start != *b"\xfftOc\0\0\0\x02" {
        return Err(io::ErrorKind::Unsupported.into());
    }
    let mut number = |at: u64| {
        let mut number = [0; 4];
        index.seek(SeekFrom::Start(at))?;
        index.read_exact(&mut number)?;
        io::Result::Ok(u64::from(u32::from_be_bytes(number)))
    };
    let first = u64::from(id[0]);
    let all = number(COUNTS + 255 * 4)?;
    let (mut low, mut high) = (if first == 0 { 0 } else { number(COUNTS + (first - 1) * 4)? }, number(COUNTS + first * 4)?);
    while low < high {
        let middle = u64::midpoint(low, high);
        let mut other = [0; 20];
        index.seek(SeekFrom::Start(IDS + middle * 20))?;
        index.read_exact(&mut other)?;
        match other.cmp(id) {
            std::cmp::Ordering::Less => low = middle + 1,
            std::cmp::Ordering::Greater => high = middle,
            std::cmp::Ordering::Equal => {
                let mut offset = [0; 4];
                // A checksum of four bytes for each is in between.
                index.seek(SeekFrom::Start(IDS + all * 24 + middle * 4))?;
                index.read_exact(&mut offset)?;
                let offset = u32::from_be_bytes(offset);
                // In a pack of more than 2 GB it is somewhere else.
                return if offset >> 31 == 0 { Ok(Some(offset.into())) } else { Err(io::ErrorKind::Unsupported.into()) };
            }
        }
    }
    Ok(None)
}

/// The lines up to the first empty one as one, as `%s` of `git log` has them.
#[expect(clippy::option_option, reason = "it may say nothing, or Git has to say")]
fn subject(commit: &[u8]) -> Option<Option<String>> {
    let commit = str::from_utf8(commit).ok()?;
    let (about, said) = commit.split_once("\n\n").unwrap_or((commit, ""));
    if about.lines().any(|line| line.starts_with("encoding ")) {
        return None;
    }
    let lines = said.lines().map(str::trim_end).skip_while(|line| line.is_empty()).take_while(|line| !line.is_empty());
    let subject = lines.collect::<Vec<_>>().join(" ");
    Some(Some(subject).filter(|subject| !subject.is_empty()))
}

async fn ask(root: &Path) -> Checkout {
    // To start a process takes a while, so each gets a thread.
    let ask = |arguments: &'static [&str]| {
        let root = root.to_owned();
        async move { tokio::spawn(async move { git(&root, arguments).await }).await.ok().flatten() }
    };
    let (place, message, remote) = tokio::join!(
        ask(&["rev-parse", "--show-prefix", "HEAD", "--symbolic-full-name", "HEAD"]),
        ask(&["log", "-1", "--format=%s"]),
        ask(&["config", "--get", "remote.origin.url"]),
    );
    let mut place = place.as_deref().into_iter().flat_map(str::lines);
    let (folder, commit) = (place.next(), place.next());
    let branch = match place.next() {
        Some(name) => name.strip_prefix("refs/heads/").map(ToOwned::to_owned),
        // Nothing is committed yet.
        None => git(root, &["symbolic-ref", "--short", "HEAD"]).await,
    };
    Checkout {
        folder: folder.unwrap_or_default().trim_end_matches('/').to_owned(),
        branch,
        commit: commit.map(ToOwned::to_owned),
        message: message.filter(|message| !message.is_empty()),
        remote,
    }
}

/// What it says when asked this, if it can.
pub async fn git(root: &Path, arguments: &[&str]) -> Option<String> {
    let output = program::output(Command::new("git").arg("-C").arg(root).args(arguments)).await.ok()?;
    let said = String::from_utf8(output.stdout).ok()?;
    output.status.success().then(|| said.trim_end().to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn reads_what_git_says() {
        let root = env::temp_dir().join(format!("everytest-git-{}", std::process::id()));
        let (top, inside, second) = (root.join("one"), root.join("one/apps/shop"), root.join("second"));
        fs::create_dir_all(&inside).unwrap();
        let run = async |arguments: &[&str]| {
            let who = ["-c", "user.name=a", "-c", "user.email=a@b.test"];
            git(&top, &[&who, arguments].concat()).await.unwrap()
        };
        let same = async |place: &Path| {
            let read = read(place).unwrap();
            assert_eq!(read, ask(place).await);
            read
        };

        run(&["init", "-q", "-b", "fix/cart"]).await;
        assert_eq!(read(&inside), None);
        run(&["config", "remote.origin.url", "git@github.com:owner/name.git"]).await;
        run(&["commit", "-q", "--allow-empty", "--cleanup=verbatim", "-m", "\nFirst line \n  and second\n\nMore"]).await;
        let first = same(&inside).await;
        assert_eq!(first.folder, "apps/shop");
        assert_eq!(first.branch.as_deref(), Some("fix/cart"));
        assert_eq!(first.message.as_deref(), Some("First line   and second"));
        assert_eq!(first.remote.as_deref(), Some("git@github.com:owner/name.git"));

        for i in 0..40 {
            run(&["commit", "-q", "--allow-empty", "-m", &format!("Number {i}")]).await;
        }
        same(&top).await;
        run(&["gc", "-q"]).await;
        assert!(!top.join(".git/refs/heads/fix/cart").exists());
        assert_eq!(same(&inside).await.message.as_deref(), Some("Number 39"));
        run(&["worktree", "add", "-q", "--detach", second.to_str().unwrap(), "HEAD"]).await;
        assert_eq!(same(&second).await.branch, None);
        // Most of the older ones are packed as what differs from a newer one.
        git(&second, &["checkout", "-q", "HEAD~7"]).await.unwrap();
        let older = checkout(&second).await;
        assert_eq!(older, ask(&second).await);
        assert_eq!(older.message.as_deref(), Some("Number 32"));

        run(&["-c", "i18n.commitEncoding=ISO-8859-1", "commit", "-q", "--allow-empty", "-m", "Old"]).await;
        assert_eq!(read(&top), None);
        assert_eq!(checkout(&top).await.message.as_deref(), Some("Old"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn leaves_to_git_what_is_not_plain() {
        let folder = env::temp_dir().join(format!("everytest-git-config-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("password"), "[http \"https://github.com/\"]\n\textraheader = a\n").unwrap();
        fs::write(folder.join("other"), "[remote \"origin\"]\n\turl = e:f\n").unwrap();
        let origin = |text: &str| remote(&format!("[core]\n\tbare = false\n{text}"), &folder);
        assert_eq!(origin(""), Some(None));
        assert_eq!(origin("[remote \"origin\"]\n\tURL = a:b\n[remote \"other\"]\n\turl = c:d\n"), Some(Some("a:b".into())));
        for file in ["password", "missing"] {
            let text = format!("[remote \"origin\"]\n\turl = a:b\n[includeIf \"gitdir:x\"]\n\tpath = {file}\n");
            assert_eq!(origin(&text), Some(Some("a:b".into())));
        }
        for text in [
            "[remote \"origin\"]\n\turl = \"a:b\"\n",
            "[remote \"origin\"]\n\turl = a:b # mine\n",
            "[include]\n\tpath = other\n",
            "[includeIf \"gitdir:x\"]\n\tpath = other\n",
            "[extensions]\n\tobjectFormat = sha256\n",
            "[core]\n\tworktree = ../other\n",
        ] {
            assert_eq!(origin(text), None, "{text}");
        }
        fs::remove_dir_all(folder).unwrap();
    }
}
