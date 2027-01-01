//! What stays on this computer for later sandboxes, and for how long.

use std::{
    ffi::OsStr,
    fs::{self, File},
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

/// What a kept sandbox consists of. Its time says when it was last used.
pub const ABOUT: &str = "about.json";
/// Its time says when a base was last used.
pub const KERNEL: &str = "vmlinux";

/// How long something stays that nobody uses, and how many kept sandboxes at most.
const UNUSED: Duration = Duration::from_secs(7 * 24 * 60 * 60);
const MOST: usize = 10;
/// How much space they may take together, in bytes. The one that was used last stays, however large it is.
pub const SPACE: u64 = 20 * 1024 * 1024 * 1024;
/// Younger things may be about to be used by a machine that starts, or by a sandbox that is being kept.
const YOUNG: Duration = Duration::from_secs(60 * 60);

pub fn use_now(file: &Path) {
    let _ = File::open(file).and_then(|file| file.set_modified(SystemTime::now()));
}

/// Removes kept sandboxes that were not used for long, and the disks and bases that none needs any more. Machines that run
/// have theirs open, so they do not notice.
pub fn remove_unused(machines: &Path, space: u64) {
    let items = |name: &str| fs::read_dir(machines.join(name)).into_iter().flatten().flatten().map(|item| item.path());
    let is_older = |path: &Path, than: Duration| {
        let time = fs::metadata(path).and_then(|about| about.modified());
        time.is_ok_and(|time| time.elapsed().is_ok_and(|age| age > than))
    };
    let name = |path: &Path| path.file_name().map(OsStr::to_string_lossy).unwrap_or_default().into_owned();
    // Those with a dot were left half done.
    let (drafts, mut kept): (Vec<PathBuf>, Vec<PathBuf>) = items("kept").partition(|path| name(path).starts_with('.'));
    kept.sort_by_key(|path| std::cmp::Reverse(fs::metadata(path.join(ABOUT)).and_then(|about| about.modified()).ok()));
    // Files have holes, so their length says little.
    let taken = |file: &Path| fs::metadata(file).map_or(0, |about| about.blocks() * 512);
    let layers: Vec<_> = items("layers").collect();
    let mut all = 0;
    let old = kept.iter().enumerate().filter(|(at, path)| {
        let about = fs::read_to_string(path.join(ABOUT)).unwrap_or_default();
        let own = fs::read_dir(path).into_iter().flatten().flatten().map(|file| file.path());
        let files = own.chain(layers.iter().filter(|layer| about.contains(&name(layer))).cloned());
        all += files.map(|file| taken(&file)).sum::<u64>();
        *at >= MOST || (*at > 0 && all > space) || is_older(&path.join(ABOUT), UNUSED)
    });
    for path in old.map(|(_, path)| path).chain(drafts.iter().filter(|path| is_older(path, YOUNG))) {
        let _ = fs::remove_dir_all(path);
    }
    let needed: Vec<_> = items("kept").filter_map(|kept| fs::read_to_string(kept.join(ABOUT)).ok()).collect();
    let is_needed = |path: &Path| needed.iter().any(|about| about.contains(&name(path)));
    for layer in items("layers").filter(|layer| is_older(layer, YOUNG) && !is_needed(layer)) {
        let _ = fs::remove_file(layer);
    }
    for base in items("").filter(|path| name(path).starts_with("base-")) {
        if is_older(&base.join(KERNEL), UNUSED) && !is_needed(&base) {
            let _ = fs::remove_dir_all(base);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn removes_only_what_nobody_uses() {
        let machines = std::env::temp_dir().join(format!("everytest-kept-{}", std::process::id()));
        let write = |path: &str, content: &str, hours: u64| {
            let path = machines.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, content).unwrap();
            let time = SystemTime::now() - Duration::from_secs(hours * 60 * 60);
            File::options().write(true).open(&path).unwrap().set_modified(time).unwrap();
        };
        write("kept/used/about.json", "base-a layer-1", 24 * 6);
        write("kept/unused/about.json", "base-b layer-2", 24 * 8);
        for (layer, hours) in [("layer-1", 900), ("layer-2", 900), ("layer-3", 0)] {
            write(&format!("layers/{layer}"), "", hours);
        }
        for (base, hours) in [("a", 900), ("b", 900), ("c", 24)] {
            write(&format!("base-{base}/vmlinux"), "", hours);
        }
        write("from/system", "", 900);
        remove_unused(&machines, SPACE);
        let is_there = |path: &str| machines.join(path).exists();
        assert!(["kept/used", "layers/layer-1", "layers/layer-3", "base-a", "base-c", "from/system"].into_iter().all(is_there));
        assert!(!["kept/unused", "layers/layer-2", "base-b"].into_iter().any(is_there));
        for number in 0..10 {
            write(&format!("kept/new-{number}/about.json"), "", number);
        }
        remove_unused(&machines, SPACE);
        assert!(is_there("kept/new-9") && !is_there("kept/used"), "only so many stay");
        write("layers/layer-4", &"x".repeat(100_000), 0);
        write("kept/new-1/about.json", "layer-4", 1);
        write("kept/new-0/memory", &"x".repeat(100_000), 0);
        remove_unused(&machines, 150_000);
        assert!(is_there("kept/new-0") && !is_there("kept/new-1"), "only so much stays, the layers included");
        remove_unused(&machines, 1);
        assert!(is_there("kept/new-0"), "the last one stays");
        fs::remove_dir_all(&machines).unwrap();
    }
}
