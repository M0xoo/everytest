//! The files of a project that its server keeps for the next machine, which is new and has none. Only what changed then has to
//! come from the command. A file is the same if its checksum is, whatever it is called.

use std::{
    collections::{HashMap, HashSet},
    env,
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};

use everytest_engine::{hash, session};
use flate2::{Compression, read::ZlibDecoder, write::ZlibEncoder};
use tokio::{io::AsyncWriteExt, process::Command, time::timeout};

use crate::{
    files::{Draft, place},
    wire::{Entry, Kind, Packing, Tells},
};

/// How much one piece of a pack has before it is compressed, so that one request can have it.
const PIECE: usize = 3 << 20;
/// A larger file is always sent.
const LARGEST: u64 = 1 << 20;
/// How many pieces a pack has at most.
pub const PIECES: usize = 32;
/// Is beside the pieces if the project lets nobody keep its files.
pub const NOT_KEPT: &str = "not-kept";
/// Is beside them if they were sent a while ago.
pub const OLD: &str = "old";
/// How long a machine waits for it. After that the command sends everything.
const PATIENCE: Duration = Duration::from_secs(5);

/// Has the program fetch the pack into `folder`, or keep the one that is there.
pub async fn carry(tells: Tells, folder: PathBuf, keeps: bool) -> io::Result<()> {
    let mut command = Command::new(env::current_exe()?);
    command.arg("pack").stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).kill_on_drop(true);
    let mut process = command.spawn()?;
    let packing = serde_json::to_vec(&Packing { tells, folder, keeps })?;
    if let Some(mut stdin) = process.stdin.take() {
        stdin.write_all(&packing).await?;
    }
    process.wait().await.map(drop)
}

/// Fetches the pack of the project into `folder`.
pub async fn fetch(tells: Tells, folder: PathBuf) {
    let _ = fs::remove_dir_all(&folder);
    if session::create_private(&folder).is_ok() {
        let _ = timeout(PATIENCE, carry(tells, folder, false)).await;
    }
}

/// Puts those of `entries` in their places that are in the pack and not there yet.
pub fn unpack(folder: &Path, root: &Path, entries: &[Entry]) {
    let mut wanted: HashMap<&str, Vec<&Entry>> = HashMap::new();
    for entry in entries {
        if place(root, &entry.path).is_ok_and(|full| fs::symlink_metadata(full).is_err()) {
            wanted.entry(&entry.hash).or_default().push(entry);
        }
    }
    for piece in pieces(folder) {
        // What is broken ends here, and the command sends the rest.
        let _ = File::open(piece).and_then(|piece| unpack_piece(&mut ZlibDecoder::new(piece), root, &wanted));
    }
}

fn unpack_piece(piece: &mut impl Read, root: &Path, wanted: &HashMap<&str, Vec<&Entry>>) -> io::Result<()> {
    loop {
        let mut size = [0; 4];
        match piece.read_exact(&mut size) {
            Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => return Ok(()),
            read => read?,
        }
        let size = u64::from(u32::from_be_bytes(size));
        if size > LARGEST {
            return Err(io::Error::other("no file in a pack is as large"));
        }
        let mut content = Vec::new();
        if piece.take(size).read_to_end(&mut content)? as u64 != size {
            return Err(io::Error::other("the pack is broken"));
        }
        // By what is in it, and not by what anybody says about it.
        for entry in wanted.get(&*hash(&content)).into_iter().flatten() {
            let _ = Draft::new(root, &entry.path).and_then(|mut draft| {
                draft.write(&content)?;
                draft.put(entry.kind)
            });
        }
    }
}

/// Makes a pack of these files. Answers whether there is something in it.
pub fn pack(folder: &Path, root: &Path, entries: &[Entry]) -> io::Result<bool> {
    let _ = fs::remove_dir_all(folder);
    session::create_private(folder)?;
    let (mut content, mut count, mut seen) = (Vec::new(), 0, HashSet::new());
    for entry in entries.iter().filter(|entry| entry.kind != Kind::Link && seen.insert(&entry.hash)) {
        let full = place(root, &entry.path)?;
        // A test may have changed or removed it by now.
        let Ok(bytes) = File::open(full).and_then(|file| {
            let mut bytes = Vec::new();
            file.take(LARGEST + 1).read_to_end(&mut bytes).map(|_| bytes)
        }) else {
            continue;
        };
        if bytes.len() as u64 > LARGEST || hash(&bytes) != entry.hash {
            continue;
        }
        if content.len() + 4 + bytes.len() > PIECE {
            write_piece(folder, count, &std::mem::take(&mut content))?;
            count += 1;
            if count == PIECES {
                return Ok(true);
            }
        }
        content.extend(u32::try_from(bytes.len()).unwrap_or_default().to_be_bytes());
        content.extend(bytes);
    }
    if !content.is_empty() {
        write_piece(folder, count, &content)?;
        count += 1;
    }
    Ok(count > 0)
}

fn write_piece(folder: &Path, number: usize, content: &[u8]) -> io::Result<()> {
    let mut encoder = ZlibEncoder::new(File::create(folder.join(number.to_string()))?, Compression::fast());
    encoder.write_all(content)?;
    encoder.finish().map(drop)
}

/// The pieces that are in `folder`, in their order.
pub fn pieces(folder: &Path) -> Vec<PathBuf> {
    (0..PIECES).map(|number| folder.join(number.to_string())).take_while(|piece| piece.is_file()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files::list;

    #[test]
    fn a_new_machine_gets_what_is_still_the_same() {
        let base = env::temp_dir().join(format!("everytest-pack-{}", std::process::id()));
        let [here, there, folder] = ["here", "there", "pack"].map(|name| base.join(name));
        fs::create_dir_all(here.join("in")).unwrap();
        fs::create_dir_all(&there).unwrap();
        for (path, text) in [("a", "one"), ("in/b", "two"), ("in/twin", "two"), ("c", "three")] {
            fs::write(here.join(path), text).unwrap();
        }
        fs::write(here.join("large"), vec![1; (LARGEST + 1) as usize]).unwrap();
        assert!(pack(&folder, &here, &list(&here).unwrap().entries).unwrap());
        fs::write(here.join("a"), "changed").unwrap();
        fs::rename(here.join("c"), here.join("moved")).unwrap();
        let entries = list(&here).unwrap().entries;
        unpack(&folder, &there, &entries);
        let text = |path: &str| fs::read_to_string(there.join(path)).ok();
        assert_eq!(["in/b", "in/twin", "moved"].map(text), ["two", "two", "three"].map(|text| Some(text.to_owned())));
        assert_eq!(["a", "c", "large"].map(text), [None, None, None]);
        // A pack with something else in it gives nothing.
        fs::remove_dir_all(&there).unwrap();
        write_piece(&folder, 0, b"\0\0\0\x03tw").unwrap();
        unpack(&folder, &there, &entries);
        assert!(!there.join("in/b").exists());
        fs::remove_dir_all(&base).unwrap();
    }
}
