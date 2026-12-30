//! Cuts the tests of a run into parts, one for each machine.

use std::{
    collections::{HashMap, HashSet},
    path::Path,
};

use crate::{
    Error, Result,
    report::identity,
    worker::{Project, Test},
};

/// What a test is called on every machine: another system, more workers or other tests beside it change nothing.
pub fn name(test: &Test, projects: &[Project], root: &Path) -> String {
    let name = identity(test, projects, root);
    let name = if cfg!(windows) { name.replace('\\', "/") } else { name };
    if test.round == 0 { name } else { format!("{name} › {}", test.round + 1) }
}

/// The names of all tests, those that have to run in one worker together.
pub fn together(tests: &[Test], projects: &[Project], root: &Path) -> Vec<Vec<String>> {
    let mut places: HashMap<&str, usize> = HashMap::new();
    let mut entries: Vec<Vec<String>> = Vec::new();
    for test in tests {
        let place = if test.is_divisible { entries.len() } else { *places.entry(&test.group).or_insert(entries.len()) };
        if place == entries.len() {
            entries.push(Vec::new());
        }
        entries[place].push(name(test, projects, root));
    }
    entries
}

/// Cuts `entries` into `count` parts that take about as long by `times`, in milliseconds, and answers which are in each. One
/// whose time nobody knows counts as the one in the middle. The same is always cut the same way.
pub fn cut(entries: &[Vec<String>], times: &HashMap<String, f64>, count: usize) -> Vec<Vec<usize>> {
    let mut known: Vec<f64> = entries.iter().flatten().filter_map(|name| times.get(name).copied()).collect();
    known.sort_by(f64::total_cmp);
    let usual = known.get(known.len() / 2).copied().unwrap_or(1.0);
    let long = |entry: &Vec<String>| entry.iter().map(|name| times.get(name).copied().unwrap_or(usual)).sum::<f64>();
    let mut order: Vec<(usize, f64)> = entries.iter().map(long).enumerate().collect();
    order.sort_by(|a, b| b.1.total_cmp(&a.1));
    let mut parts = vec![(0.0_f64, Vec::new()); count.max(1)];
    for (index, long) in order {
        if let Some((all, part)) = parts.iter_mut().min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.len().cmp(&b.1.len()))) {
            *all += long;
            part.push(index);
        }
    }
    let sorted = |(_, mut part): (f64, Vec<usize>)| {
        part.sort_unstable();
        part
    };
    parts.into_iter().map(sorted).collect()
}

/// Leaves the tests with these names. One that is not there means that this machine has other files than the one that asks.
pub(crate) fn keep(tests: &mut Vec<Test>, names: &[String], projects: &[Project], root: &Path) -> Result<()> {
    let mut wanted: HashSet<&str> = names.iter().map(String::as_str).collect();
    let mut found = HashSet::new();
    tests.retain(|test| {
        let name = name(test, projects, root);
        wanted.contains(name.as_str()) && {
            found.insert(name);
            true
        }
    });
    wanted.retain(|name| !found.contains(*name));
    match wanted.iter().min() {
        None => Ok(()),
        Some(first) => {
            Err(Error::Setup(format!("{} of the tests this part has to run are not here, such as \"{first}\"", wanted.len())))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entries(names: &[&str]) -> Vec<Vec<String>> {
        names.iter().map(|together| together.split('+').map(ToOwned::to_owned).collect()).collect()
    }

    fn test(title: &str, group: &str, is_divisible: bool, round: usize) -> Test {
        Test {
            file: "/shop/a.ts".into(),
            titles: vec![title.into()],
            group: group.into(),
            is_divisible,
            round,
            ..Test::default()
        }
    }

    fn projects() -> Vec<Project> {
        vec![Project { name: "web".into(), dependencies: Vec::new(), teardown: None, browser: "chromium".into() }]
    }

    #[test]
    fn parts_take_about_as_long() {
        let times =
            [("a", 9.0), ("b", 5.0), ("c", 4.0), ("d", 1.0), ("e", 1.0)].map(|(name, long)| (name.to_owned(), long)).into();
        assert_eq!(cut(&entries(&["d", "a", "b", "c", "e"]), &times, 2), [vec![0, 1], vec![2, 3, 4]]);
        // Those that belong together stay so, and `new` takes as long as the one in the middle.
        assert_eq!(cut(&entries(&["b+c", "a", "new"]), &times, 2), [vec![0, 2], vec![1]]);
        assert_eq!(cut(&entries(&["x", "y", "z", "w"]), &HashMap::new(), 2), [vec![0, 2], vec![1, 3]]);
        assert_eq!(cut(&entries(&["x"]), &HashMap::new(), 3), [vec![0], vec![], vec![]]);
    }

    #[test]
    fn names_and_groups_do_not_depend_on_the_machine() {
        let tests =
            [test("one", "g", false, 0), test("two", "g", false, 0), test("three", "h", true, 0), test("four", "h", true, 1)];
        let found = together(&tests, &projects(), Path::new("/shop"));
        assert_eq!(
            found,
            [vec!["web › a.ts › one", "web › a.ts › two"], vec!["web › a.ts › three"], vec!["web › a.ts › four › 2"]]
        );
    }

    #[test]
    fn keeps_what_a_part_names_and_misses_none() {
        let mut tests = vec![test("one", "g", false, 0), test("two", "g", false, 0)];
        let named = |title: &str| vec![format!("web › a.ts › {title}")];
        keep(&mut tests, &named("two"), &projects(), Path::new("/shop")).unwrap();
        assert_eq!(tests.len(), 1);
        let problem = keep(&mut tests, &named("three"), &projects(), Path::new("/shop")).unwrap_err().to_string();
        assert!(problem.contains("such as \"web › a.ts › three\""), "{problem}");
    }
}
