//! What became slower or faster between two runs, and where.

use std::{
    cmp::Reverse,
    collections::{BTreeMap, HashMap},
};

use serde::Serialize;

use super::{MOST, Owner, Ran, Run, shares, tenths};

/// Tests take a little more or less every time.
const NOISE_MS: f64 = 20.0;
const NOISE_SHARE: f64 = 0.1;

#[derive(Debug, Serialize)]
pub struct Comparison {
    /// The whole runs.
    pub before_ms: f64,
    pub after_ms: f64,
    /// Tests that both runs have.
    pub tests: usize,
    /// How much more or less time those took, by what it went on.
    pub phases: Vec<Change>,
    /// Those that changed by more than tests do anyway, the most first.
    pub changed: Vec<ChangedTest>,
    pub added: usize,
    pub removed: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct Change {
    pub kind: String,
    pub owner: Owner,
    pub ms: f64,
}

#[derive(Debug, Serialize)]
pub struct ChangedTest {
    pub title: String,
    pub before_ms: f64,
    pub after_ms: f64,
    pub phases: Vec<Change>,
}

pub fn compare(before: &Run, after: &Run) -> Comparison {
    let known: HashMap<&str, &Ran> = before.ran().map(|(test, _)| (test.id.as_str(), test)).collect();
    let mut all = BTreeMap::new();
    let mut changed = Vec::new();
    let mut tests = 0;
    for (test, _) in after.ran() {
        let Some(old) = known.get(test.id.as_str()) else { continue };
        tests += 1;
        let mut changes = BTreeMap::new();
        for (ran, sign) in [(*old, -1.0), (test, 1.0)] {
            for share in shares(ran.segments(), false) {
                *changes.entry((share.kind.clone(), share.owner)).or_default() += sign * share.ms;
                *all.entry((share.kind, share.owner)).or_default() += sign * share.ms;
            }
        }
        let (before_ms, after_ms) = (old.duration.unwrap_or_default(), test.duration.unwrap_or_default());
        if (after_ms - before_ms).abs() > NOISE_MS.max(before_ms * NOISE_SHARE) {
            changed.push(ChangedTest { title: test.title.clone(), before_ms, after_ms, phases: sorted(changes) });
        }
    }
    changed.sort_by_key(|test| Reverse(tenths((test.after_ms - test.before_ms).abs())));
    changed.truncate(MOST);
    Comparison {
        before_ms: before.duration_ms,
        after_ms: after.duration_ms,
        tests,
        phases: sorted(all),
        changed,
        added: after.ran().count() - tests,
        removed: known.len().saturating_sub(tests),
    }
}

/// The largest change first, without those that are none.
fn sorted(changes: BTreeMap<(String, Owner), f64>) -> Vec<Change> {
    let change = |((kind, owner), ms): ((String, Owner), f64)| Change { owner, kind, ms: (ms * 10.0).round() / 10.0 };
    let mut changes: Vec<_> = changes.into_iter().map(change).filter(|change| change.ms != 0.0).collect();
    changes.sort_by_key(|change| Reverse(tenths(change.ms.abs())));
    changes
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{
        super::tests::{run, test},
        *,
    };

    #[test]
    fn says_which_test_became_slower_and_why() {
        let phases = |sleep: u64| json!([{ "kind": "code", "at": 0, "ms": 100 }, { "kind": "sleep", "at": 100, "ms": sleep }]);
        let before =
            run(json!([test("a", 0, 0, 200, phases(100)), test("b", 0, 0, 200, phases(100)), test("gone", 0, 0, 9, json!([]))]));
        let after = run(json!([test("a", 0, 0, 205, phases(105)), test("b", 0, 0, 600, phases(500))]));
        let comparison = compare(&before, &after);
        assert_eq!((comparison.tests, comparison.added, comparison.removed), (2, 0, 1));
        let [slower] = &comparison.changed[..] else { panic!("{comparison:?}") };
        assert_eq!((slower.title.as_str(), slower.before_ms, slower.after_ms), ("b", 200.0, 600.0));
        assert_eq!((slower.phases[0].kind.as_str(), slower.phases[0].ms), ("sleep", 400.0));
        assert_eq!((comparison.phases[0].kind.as_str(), comparison.phases[0].ms), ("sleep", 405.0));
    }
}
