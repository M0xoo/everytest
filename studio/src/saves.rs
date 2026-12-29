//! Notices when files of a folder are saved.

use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, Weak,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant, SystemTime},
};

pub struct Saved {
    pub root: PathBuf,
    /// With the time of the change, or nothing where the file is gone.
    pub files: Vec<(PathBuf, Option<SystemTime>)>,
}

/// Written by tools, not by people.
const LEFT_OUT: &[&str] = &["node_modules", "target", "dist", "build", "test-results", "playwright-report", "blob-report"];
const MOST: usize = 20_000;

fn times(folder: &Path, found: &mut HashMap<PathBuf, SystemTime>) {
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if found.len() >= MOST || name.starts_with('.') || LEFT_OUT.contains(&&*name) || name.ends_with("-snapshots") {
            continue;
        }
        let Ok(kind) = entry.file_type() else { continue };
        if kind.is_dir() {
            times(&entry.path(), found);
        } else if let Ok(at) = entry.metadata().and_then(|about| about.modified()) {
            found.insert(entry.path(), at);
        }
    }
}

static CURRENT: Mutex<Weak<AtomicBool>> = Mutex::new(Weak::new());

/// Watches `root` until another folder is watched instead.
pub fn watch(root: &Path, tell: impl Fn(Saved) + Send + 'static) {
    let is_over = Arc::new(AtomicBool::new(false));
    let before = std::mem::replace(&mut *CURRENT.lock().unwrap(), Arc::downgrade(&is_over));
    if let Some(before) = before.upgrade() {
        before.store(true, Ordering::Relaxed);
    }
    let root = root.to_owned();
    thread::spawn(move || {
        let mut known = HashMap::new();
        times(&root, &mut known);
        let mut pause = Duration::from_millis(400);
        while !is_over.load(Ordering::Relaxed) {
            thread::sleep(pause);
            let began = Instant::now();
            let mut found = HashMap::new();
            times(&root, &mut found);
            // Large folders are looked at less often.
            pause = (began.elapsed() * 20).max(Duration::from_millis(400));
            let mut files: Vec<_> = found
                .iter()
                .filter(|(file, at)| known.get(*file) != Some(at))
                .map(|(file, at)| (file.clone(), Some(*at)))
                .collect();
            files.extend(known.keys().filter(|file| !found.contains_key(*file)).map(|file| (file.clone(), None)));
            known = found;
            if !files.is_empty() {
                tell(Saved { root: root.clone(), files });
            }
        }
    });
}
