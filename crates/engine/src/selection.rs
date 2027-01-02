//! Which of the tests that were found a run is about.

use std::{
    collections::{BTreeSet, HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use everytest_protocol::program;
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;
use sha1::{Digest, Sha1};

use crate::{
    Error, Result, for_node,
    report::{LAST_RUN, identity},
    worker::{Project, Shard, Test},
};

/// The projects with these names, in which `*` stands for anything, or all of them.
pub fn projects_named(names: &[String], projects: &[Project]) -> Result<BTreeSet<usize>> {
    if names.is_empty() {
        return Ok((0..projects.len()).collect());
    }
    let mut found = BTreeSet::new();
    for name in names {
        let fits = |project: &Project| is_like(&name.to_lowercase(), &project.name.to_lowercase());
        found.extend((0..projects.len()).filter(|index| fits(&projects[*index])));
        if !projects.iter().any(fits) {
            let named = projects.iter().filter(|project| !project.name.is_empty());
            let known: Vec<_> = named.map(|project| format!("\"{}\"", project.name)).collect();
            let known =
                if known.is_empty() { ", as none has a name".to_owned() } else { format!("; there is {}", known.join(", ")) };
            return Err(Error::Setup(format!("there is no project \"{name}\"{known}")));
        }
    }
    Ok(found)
}

fn is_like(pattern: &str, name: &str) -> bool {
    let Some((start, rest)) = pattern.split_once('*') else { return pattern == name };
    let Some(name) = name.strip_prefix(start) else { return false };
    name.char_indices().map(|(at, _)| at).chain([name.len()]).any(|at| is_like(rest, &name[at..]))
}

/// The projects that have to run because of others: what those depend on, and what cleans up after that.
pub fn needed(wanted: &BTreeSet<usize>, projects: &[Project]) -> BTreeSet<usize> {
    let place = |name: &String| projects.iter().position(|project| project.name == *name);
    let around = |index: usize| projects[index].dependencies.iter().chain(&projects[index].teardown).filter_map(place);
    let mut needed = BTreeSet::new();
    let mut waiting: Vec<_> = wanted.iter().flat_map(|index| around(*index)).collect();
    while let Some(index) = waiting.pop() {
        if needed.insert(index) {
            waiting.extend(around(index));
        }
    }
    needed
}

/// A line in a list of tests: one test, or all in a suite or a file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Listed {
    pub project: Option<String>,
    /// Its path from the folder of the tests.
    pub file: String,
    pub titles: Vec<String>,
}

impl Listed {
    /// Reads a list such as `[chromium] › login.spec.ts:3:5 › signs in`, with one on each line.
    pub fn read(list: &str) -> Result<Vec<Self>> {
        let lines = list.lines().map(str::trim).filter(|line| !line.is_empty() && !line.starts_with('#'));
        lines.map(Self::read_line).collect()
    }

    fn read_line(line: &str) -> Result<Self> {
        let mut parts = line.split(if line.contains('›') { '›' } else { '>' }).map(str::trim).peekable();
        let project = parts.next_if(|part| part.starts_with('[')).map(|part| {
            let name = part[1..].strip_suffix(']');
            name.map(ToOwned::to_owned).ok_or_else(|| Error::Setup(format!("a list of tests has no name for {line}")))
        });
        let file = parts.next().unwrap_or_default();
        let without_number = |file: &str| match file.rsplit_once(':') {
            Some((file, number)) if number.parse::<u32>().is_ok() => file.to_owned(),
            _ => file.to_owned(),
        };
        let file = without_number(&without_number(file)).replace('\\', "/");
        Ok(Self { project: project.transpose()?, file, titles: parts.map(ToOwned::to_owned).collect() })
    }

    pub fn includes<T: AsRef<str>>(&self, project: &str, file: &str, titles: &[T]) -> bool {
        self.project.as_ref().is_none_or(|name| name == project)
            && self.file == file
            && self.titles.len() <= titles.len()
            && self.titles.iter().zip(titles).all(|(listed, title)| listed == title.as_ref())
    }
}

/// What the last run says that failed or never ran. `None` if there was no last run.
pub fn failed_last(file: &Path) -> Option<HashSet<String>> {
    let last: Json = serde_json::from_slice(&fs::read(file).ok()?).ok()?;
    let texts = |values: Vec<&Json>| values.into_iter().filter_map(|value| value.as_str().map(ToOwned::to_owned)).collect();
    if let Some(failed) = last["failedTests"].as_array() {
        return Some(texts(failed.iter().collect()));
    }
    let open = ["failed", "did_not_run", "interrupted"];
    let failed = last["tests"].as_array()?.iter().filter(|test| test["verdict"].as_str().is_some_and(|it| open.contains(&it)));
    Some(texts(failed.map(|test| &test["id"]).collect()))
}

/// Whether the last run left `test` waiting where it stopped.
pub fn waited_last(test: &Test, projects: &[Project], root: &Path) -> bool {
    let last = fs::read(root.join(LAST_RUN)).ok().and_then(|last| serde_json::from_slice::<Json>(&last).ok());
    let id = identity(test, projects, root);
    last.and_then(|last| Some(last["tests"].as_array()?.iter().any(|test| test["id"] == *id && test["kept"] == true)))
        .unwrap_or(false)
}

pub fn keep_failed(tests: &mut Vec<Test>, failed: &HashSet<String>, projects: &[Project], root: &Path) {
    tests.retain(|test| failed.contains(&identity(test, projects, root)) || failed.contains(&test.id));
}

/// The files under `root` that changed since `reference`.
pub fn changed_since(reference: &str, root: &Path) -> Result<Vec<PathBuf>> {
    let git = |arguments: &[&str]| {
        let output = program::output_blocking(Command::new("git").arg("-C").arg(root).args(arguments))
            .map_err(Error::io("cannot run git"))?;
        if !output.status.success() {
            let problem = String::from_utf8_lossy(&output.stderr);
            return Err(Error::Setup(format!("cannot tell what changed: {}", problem.trim())));
        }
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    };
    let top = PathBuf::from(git(&["rev-parse", "--show-toplevel"])?.trim_end());
    let changed = git(&["diff", "--name-only", "-z", reference, "--"])?;
    let new = git(&["ls-files", "--others", "--exclude-standard", "--full-name", "-z"])?;
    Ok(changed.split('\0').chain(new.split('\0')).filter(|name| !name.is_empty()).map(|name| top.join(name)).collect())
}

/// Leaves the tests whose file is one of `changed`, or imports one.
pub fn keep_changed(tests: &mut Vec<Test>, changed: &[PathBuf]) {
    let real = |path: &Path| path.canonicalize().unwrap_or_else(|_| path.to_owned());
    let changed: HashSet<_> = changed.iter().map(|path| real(path)).collect();
    let mut known = HashMap::new();
    tests.retain(|test| {
        *known
            .entry(test.file.clone())
            .or_insert_with(|| for_node::with_imports(&test.file).iter().any(|file| changed.contains(&real(file))))
    });
}

/// Puts what runs together in the order that Playwright gives it for this seed.
pub fn shuffle(tests: &mut [Test], seed: &str) {
    let mut keys: HashMap<String, [u8; 20]> = HashMap::new();
    for test in &*tests {
        keys.entry(test.group.clone()).or_insert_with(|| Sha1::digest(format!("{seed}\u{1e}{}", test.id)).into());
    }
    tests.sort_by_key(|test| keys[&test.group]);
}

/// Splits what is only together to share its hooks between the workers.
pub fn divide(tests: &mut [Test], workers: usize) {
    let mut sizes: HashMap<String, usize> = HashMap::new();
    for test in tests.iter().filter(|test| test.is_divisible) {
        *sizes.entry(test.group.clone()).or_default() += 1;
    }
    let mut places: HashMap<String, usize> = HashMap::new();
    for test in tests.iter_mut().filter(|test| test.is_divisible) {
        let place = places.entry(test.group.clone()).or_default();
        let part = *place / sizes[&test.group].div_ceil(workers);
        *place += 1;
        test.group += &format!(":{part}");
    }
}

/// Whether the project's Playwright leaves tests that are skipped out of the sizes of shards, as it does since 1.64.
pub fn weighs_without_skipped(root: &Path) -> bool {
    let package = root.ancestors().find_map(|folder| fs::read(folder.join("node_modules/@playwright/test/package.json")).ok());
    let package = package.and_then(|text| serde_json::from_slice::<Json>(&text).ok());
    let version = package.as_ref().and_then(|package| package["version"].as_str()).unwrap_or_default();
    let mut numbers = version.split('.').map_while(|number| number.parse::<u32>().ok());
    numbers.next().zip(numbers.next()).is_none_or(|version| version >= (1, 64))
}

/// Leaves one of the parts that all tests are split into, the same as Playwright does. Tests that run together stay
/// together, and those that share hooks are split between the shards as between workers.
pub fn keep_shard(tests: &mut Vec<Test>, shard: Shard, without_skipped: bool) -> Result<()> {
    struct Part {
        place: (usize, usize, usize, usize),
        tests: Vec<usize>,
        size: usize,
    }
    let Shard { current, total } = shard;
    if current == 0 || current > total {
        return Err(Error::Setup(format!("there is no shard {current} of {total}; they count from 1")));
    }
    let mut divided = tests.clone();
    divide(&mut divided, total);
    let mut files = HashMap::new();
    let mut parts: HashMap<&str, Part> = HashMap::new();
    for (index, test) in divided.iter().enumerate() {
        let file = *files.entry((test.project, &test.file)).or_insert(index);
        let is_whole_file = test.group == format!("{}:{}:file:{}", test.project, test.file.display(), test.round);
        let kind = if is_whole_file { 0 } else { 1 + usize::from(test.is_divisible) };
        let place = (test.project, test.round, file, kind);
        let part = parts.entry(&test.group).or_insert_with(|| Part { place, tests: Vec::new(), size: 0 });
        part.tests.push(index);
        let is_skipped = test.annotations.iter().any(|said| said["type"] == "skip" || said["type"] == "fixme");
        part.size += usize::from(!(without_skipped && is_skipped));
    }
    let mut parts: Vec<_> = parts.into_values().collect();
    parts.sort_by_key(|part| (part.place, part.tests[0]));
    if parts.iter().all(|part| part.size == 0) {
        parts.iter_mut().for_each(|part| part.size = part.tests.len());
    }
    let all: usize = parts.iter().map(|part| part.size).sum();
    let (size, more) = (all / total, all % total);
    let from = size * (current - 1) + more.min(current - 1);
    let to = from + size + usize::from(current <= more);
    let mut before: usize = 0;
    let mut kept = HashSet::new();
    for part in parts {
        // One with nothing to run goes with the one before it.
        let position = if part.size == 0 { before.saturating_sub(1) } else { before };
        if (from..to).contains(&position) {
            kept.extend(part.tests);
        }
        before += part.size;
    }
    let mut index = 0..;
    tests.retain(|_| index.next().is_some_and(|index| kept.contains(&index)));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project(name: &str, dependencies: &[&str], teardown: Option<&str>) -> Project {
        Project {
            name: name.into(),
            dependencies: dependencies.iter().map(ToString::to_string).collect(),
            teardown: teardown.map(Into::into),
            browser: "chromium".into(),
            workers: None,
        }
    }

    fn test(group: usize, index: usize) -> Test {
        Test { project: 0, file: "a".into(), index, group: group.to_string(), ..Test::default() }
    }

    #[test]
    fn finds_projects() {
        let projects = [project("mobile chrome", &[], None), project("Mobile Safari", &[], None), project("api", &[], None)];
        let named = |name: &str| projects_named(&[name.into()], &projects).map(Vec::from_iter);
        assert_eq!(named("mobile*").unwrap(), [0, 1]);
        assert_eq!(named("*a*i").unwrap(), [1, 2]);
        assert_eq!(named("API").unwrap(), [2]);
        assert!(named("ap").is_err());
    }

    #[test]
    fn needs_what_cleans_up() {
        let projects = [project("setup", &[], Some("cleanup")), project("cleanup", &[], None), project("main", &["setup"], None)];
        assert_eq!(Vec::from_iter(needed(&BTreeSet::from([2]), &projects)), [0, 1]);
    }

    #[test]
    fn divides_evenly() {
        let mut tests: Vec<_> = (0..5).map(|index| Test { is_divisible: true, ..test(0, index) }).collect();
        divide(&mut tests, 2);
        assert_eq!(tests.iter().map(|test| test.group.as_str()).collect::<Vec<_>>(), ["0:0", "0:0", "0:0", "0:1", "0:1"]);
    }

    #[test]
    fn reads_a_list() {
        let list = "# of today\n\n[mobile] › a/login.spec.ts:3:5 › form › signs in\r\n  shop.spec.ts > buys\nall.spec.ts\n";
        let [test, other, file] = &Listed::read(list).unwrap()[..] else { panic!() };
        assert!(test.includes("mobile", "a/login.spec.ts", &["form", "signs in"]));
        assert!(!test.includes("desktop", "a/login.spec.ts", &["form", "signs in"]));
        assert!(!test.includes("mobile", "a/login.spec.ts", &["form"]));
        assert!(other.includes("", "shop.spec.ts", &["buys", "twice"]));
        assert!(!other.includes("", "shop.spec.ts", &["buys twice"]));
        assert!(file.includes("any", "all.spec.ts", &["one"]));
        assert!(Listed::read("[mobile › a.spec.ts").is_err());
    }

    #[test]
    fn shuffles_groups_and_not_what_is_in_them() {
        let all: Vec<_> = (0..9).map(|at| Test { id: at.to_string(), ..test(at / 3, at) }).collect();
        let order = |seed: &str| {
            let mut tests = all.clone();
            shuffle(&mut tests, seed);
            tests.into_iter().map(|test| test.id).collect::<String>()
        };
        assert_eq!(order("a"), order("a"));
        let orders: BTreeSet<_> = (0..40).map(|seed| order(&seed.to_string())).collect();
        assert_eq!(orders.len(), 6);
        assert!(orders.iter().all(|order| ["012", "345", "678"].iter().all(|group| order.contains(group))));
    }

    #[test]
    fn splits_without_losing_any() {
        let all: Vec<_> =
            [3, 1, 4, 1, 5].iter().enumerate().flat_map(|(group, size)| (0..*size).map(move |i| test(group, i))).collect();
        let sizes = (1..=3).map(|current| {
            let mut tests = all.clone();
            keep_shard(&mut tests, Shard { current, total: 3 }, true).unwrap();
            tests.len()
        });
        assert_eq!(sizes.sum::<usize>(), all.len());
        assert!(keep_shard(&mut all.clone(), Shard { current: 4, total: 3 }, true).is_err());
    }

    #[test]
    fn splits_shared_hooks_between_shards() {
        let all: Vec<_> = (0..6).map(|index| Test { is_divisible: true, ..test(0, index) }).collect();
        let kept = [1, 2, 3].map(|current| {
            let mut tests = all.clone();
            keep_shard(&mut tests, Shard { current, total: 3 }, true).unwrap();
            assert!(tests.iter().all(|test| test.group == "0"));
            tests.iter().map(|test| test.index).collect::<Vec<_>>()
        });
        assert_eq!(kept, [[0, 1], [2, 3], [4, 5]]);
    }

    #[test]
    fn skipped_tests_weigh_nothing_since_playwright_1_64() {
        let skip = serde_json::json!({ "type": "skip" });
        let all: Vec<_> =
            (0..6).map(|index| Test { annotations: vec![skip.clone(); usize::from(index < 2)], ..test(index, index) }).collect();
        let first = |without_skipped| {
            let mut tests = all.clone();
            keep_shard(&mut tests, Shard { current: 1, total: 2 }, without_skipped).unwrap();
            tests.len()
        };
        assert_eq!((first(true), first(false)), (4, 3));
    }
}
