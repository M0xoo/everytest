//! When Playwright looks again. A suite written for it may pass only because of these pauses.

use std::{cell::OnceCell, fs, path::Path};

use serde_json::Value;

/// Of `expect.poll` and `toPass`, in milliseconds. The last one is taken again and again.
pub const POLL: [f64; 4] = [100.0, 250.0, 500.0, 1000.0];

thread_local! {
    /// A worker runs the tests of one project.
    static MINOR: OnceCell<Option<u32>> = const { OnceCell::new() };
}

/// Between two looks of an `expect` at a page, for the Playwright installed at `root`.
pub fn of_page(root: &Path, timeout: f64) -> Vec<u64> {
    between_looks(MINOR.with(|minor| *minor.get_or_init(|| installed(root))), timeout)
}

fn between_looks(minor: Option<u32>, timeout: f64) -> Vec<u64> {
    if minor.is_some_and(|minor| minor < 60) {
        return vec![0, 100, 250, 500, 1000];
    }
    // A long pause would leave too little of a short time.
    let fits = |pause: &u32| timeout <= 0.0 || f64::from(*pause) <= timeout / 5.0;
    [0, 20, 50, 100, 100, 500].into_iter().filter(fits).map(u64::from).collect()
}

/// The 58 of 1.58.1.
fn installed(root: &Path) -> Option<u32> {
    root.ancestors().find_map(|folder| {
        let text = fs::read_to_string(folder.join("node_modules/@playwright/test/package.json")).ok()?;
        let about: Value = serde_json::from_str(&text).ok()?;
        about["version"].as_str()?.strip_prefix("1.")?.split('.').next()?.parse().ok()
    })
}

#[cfg(test)]
mod tests {
    use super::between_looks;

    #[test]
    fn are_those_of_each_version() {
        assert_eq!(between_looks(Some(59), 5000.0), [0, 100, 250, 500, 1000]);
        assert_eq!(between_looks(Some(60), 5000.0), [0, 20, 50, 100, 100, 500]);
        assert_eq!(between_looks(None, 0.0), [0, 20, 50, 100, 100, 500]);
        assert_eq!(between_looks(None, 1000.0), [0, 20, 50, 100, 100]);
        assert_eq!(between_looks(None, 200.0), [0, 20]);
    }
}
