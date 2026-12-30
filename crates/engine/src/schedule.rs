//! Which tests run next.

use std::{
    collections::{BTreeSet, HashMap, HashSet, VecDeque},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use crate::{
    Error, Result, formats,
    worker::{Project, Test, Turn, WorkerId},
};

/// Tests that run in order in one worker.
#[derive(Debug, Clone, PartialEq)]
pub struct Group {
    pub project: usize,
    pub file: PathBuf,
    pub tests: Vec<Turn>,
}

/// The groups of one file that nobody took yet.
#[derive(Debug)]
struct Batch {
    groups: VecDeque<Group>,
    /// Who took the first of them, and so has read the file.
    reader: Option<WorkerId>,
}

impl Batch {
    fn file(&self) -> &Path {
        self.groups.front().map_or(Path::new(""), |group| &group.file)
    }
}

/// What is left of a run, for those who hand it out and for workers that go on by themselves.
#[derive(Debug, Clone)]
pub struct Queue(Arc<Mutex<Left>>);

#[derive(Debug)]
pub struct Left {
    pub schedule: Schedule,
    /// The files that only Node can run.
    pub for_node: HashSet<PathBuf>,
    /// Whether the last test may have to be kept, which is not for a worker to decide.
    keeps_last: bool,
}

impl Queue {
    pub fn new(schedule: Schedule, for_node: HashSet<PathBuf>, keeps_last: bool) -> Self {
        Self(Arc::new(Mutex::new(Left { schedule, for_node, keeps_last })))
    }

    pub fn left(&self) -> MutexGuard<'_, Left> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Takes the next group for one of our own workers, whose last one is over and passed. Without one, that is still
    /// to be reported with [`Schedule::finish`].
    pub fn go_on(&self, worker: WorkerId) -> Option<Group> {
        let Left { schedule, for_node, keeps_last } = &mut *self.left();
        if *keeps_last && schedule.waiting(|_| true) <= 1 {
            return None;
        }
        let group = schedule.next(worker, |file| !for_node.contains(file) && formats::run_by(file).is_none())?;
        schedule.finish(None);
        Some(group)
    }

    /// Ends the run for workers that would go on.
    pub fn close(&self) {
        self.left().schedule.phases.clear();
    }
}

/// Groups in phases; a phase starts once everything its projects depend on has passed.
#[derive(Debug)]
pub struct Schedule {
    phases: VecDeque<VecDeque<Batch>>,
    /// The projects that wait for each project, however indirectly.
    dependents: Vec<BTreeSet<usize>>,
    /// The projects that clean up after others.
    teardowns: BTreeSet<usize>,
    running: usize,
}

impl Schedule {
    pub fn new(tests: &[Test], projects: &[Project]) -> Result<Self> {
        let mut levels = levels(projects)?;
        let dependents: Vec<_> = (0..projects.len()).map(|index| dependents(index, projects)).collect();
        let mut teardowns = BTreeSet::new();
        for (index, project) in projects.iter().enumerate() {
            let Some(name) = &project.teardown else { continue };
            let teardown = projects
                .iter()
                .position(|project| project.name == *name)
                .ok_or_else(|| Error::Setup(format!("the project \"{}\" has an unknown teardown \"{name}\"", project.name)))?;
            let last =
                dependents[index].iter().chain([&index]).filter(|other| **other != teardown).map(|other| levels[*other]).max();
            teardowns.insert(teardown);
            levels[teardown] = levels[teardown].max(last.unwrap_or(0) + 1);
        }
        let mut phases = vec![VecDeque::new(); levels.iter().max().map_or(0, |level| level + 1)];
        let mut places: HashMap<&str, (usize, usize)> = HashMap::new();
        for test in tests {
            let phase = levels[test.project];
            let (phase, position) = *places.entry(&test.group).or_insert_with(|| {
                let group = Group { project: test.project, file: test.file.clone(), tests: Vec::new() };
                phases[phase].push_back(group);
                (phase, phases[phase].len() - 1)
            });
            phases[phase][position].tests.push(Turn { index: test.index, attempt: 0 });
        }
        let phases = phases.into_iter().filter(|phase| !phase.is_empty()).map(batches).collect();
        Ok(Self { phases, dependents, teardowns, running: 0 })
    }

    /// The most groups that could ever run at once.
    pub fn width(&self) -> usize {
        self.phases.iter().map(|phase| phase.iter().map(|batch| batch.groups.len()).sum()).max().unwrap_or(0)
    }

    /// Takes a group for a worker from a file that `fits`; `None` when none can start now. Reading a file takes time, so a
    /// worker stays with the one it has, then takes one that nobody has, and only then helps another worker.
    pub fn next(&mut self, worker: WorkerId, fits: impl Fn(&Path) -> bool) -> Option<Group> {
        let phase = self.phases.front_mut()?;
        let fitting = phase.iter().enumerate().filter(|(_, batch)| fits(batch.file()));
        let (index, _) =
            fitting.min_by_key(|(_, batch)| batch.reader.map_or(1, |reader| if reader == worker { 0 } else { 2 }))?;
        let batch = &mut phase[index];
        batch.reader.get_or_insert(worker);
        let group = batch.groups.pop_front();
        if batch.groups.is_empty() {
            phase.remove(index);
        }
        self.running += 1;
        group
    }

    /// How many of the groups that can start now are from files like this.
    pub fn waiting(&self, is_like: impl Fn(&Path) -> bool) -> usize {
        let like =
            |phase: &VecDeque<Batch>| phase.iter().filter(|batch| is_like(batch.file())).map(|batch| batch.groups.len()).sum();
        self.phases.front().map_or(0, like)
    }

    /// Reports a taken group as over, with what still has to run because of it.
    pub fn finish(&mut self, again: Option<Group>) {
        self.running -= 1;
        if let Some(phase) = self.phases.front_mut() {
            again.into_iter().for_each(|group| phase.push_front(Batch { groups: [group].into(), reader: None }));
        }
        self.advance();
    }

    /// Goes on to the next phase that has something to do once the current one is over.
    fn advance(&mut self) {
        while self.running == 0 && self.phases.front().is_some_and(VecDeque::is_empty) {
            self.phases.pop_front();
        }
    }

    /// Gives up on what waits for a project that failed.
    pub fn abandon_dependents(&mut self, failed: usize) {
        for phase in &mut self.phases {
            retain(phase, |group| !self.dependents[failed].contains(&group.project));
        }
        self.advance();
    }

    /// Gives up on everything but what cleans up.
    pub fn abandon_all(&mut self) {
        for phase in &mut self.phases {
            retain(phase, |group| self.teardowns.contains(&group.project));
        }
        self.advance();
    }

    /// Whether nothing is left to hand out.
    pub fn is_last(&self) -> bool {
        self.phases.iter().all(VecDeque::is_empty)
    }

    pub fn is_done(&self) -> bool {
        self.running == 0 && self.is_last()
    }
}

fn batches(groups: VecDeque<Group>) -> VecDeque<Batch> {
    let mut batches: VecDeque<Batch> = VecDeque::new();
    for group in groups {
        match batches.back_mut() {
            Some(batch) if batch.file() == group.file => batch.groups.push_back(group),
            _ => batches.push_back(Batch { groups: [group].into(), reader: None }),
        }
    }
    batches
}

fn retain(phase: &mut VecDeque<Batch>, is_kept: impl Fn(&Group) -> bool) {
    phase.iter_mut().for_each(|batch| batch.groups.retain(&is_kept));
    phase.retain(|batch| !batch.groups.is_empty());
}

fn dependents(index: usize, projects: &[Project]) -> BTreeSet<usize> {
    let mut found = BTreeSet::new();
    let mut waiting = vec![index];
    while let Some(index) = waiting.pop() {
        let next = (0..projects.len()).filter(|other| projects[*other].dependencies.contains(&projects[index].name));
        waiting.extend(next.filter(|other| found.insert(*other)));
    }
    found
}

/// How many projects each project waits for, one after the other.
fn levels(projects: &[Project]) -> Result<Vec<usize>> {
    fn level(index: usize, projects: &[Project], trail: &mut Vec<usize>) -> Result<usize> {
        if trail.contains(&index) {
            return Err(Error::Setup(format!("the project \"{}\" depends on itself", projects[index].name)));
        }
        trail.push(index);
        let mut highest = 0;
        for name in &projects[index].dependencies {
            let dependency = projects.iter().position(|project| project.name == *name).ok_or_else(|| {
                Error::Setup(format!("the project \"{}\" depends on an unknown \"{name}\"", projects[index].name))
            })?;
            highest = highest.max(level(dependency, projects, trail)? + 1);
        }
        trail.pop();
        Ok(highest)
    }
    (0..projects.len()).map(|index| level(index, projects, &mut Vec::new())).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project(name: &str, dependencies: &[&str]) -> Project {
        Project {
            name: name.into(),
            dependencies: dependencies.iter().map(|&d| d.into()).collect(),
            teardown: None,
            browser: "chromium".into(),
        }
    }

    fn test(project: usize, file: &str, index: usize, group: &str) -> Test {
        Test { project, file: file.into(), index, group: group.into(), ..Test::default() }
    }

    #[test]
    fn keeps_groups_together_and_in_order() {
        let tests = [test(0, "a", 0, "a"), test(0, "b", 0, "b"), test(0, "a", 1, "a")];
        let mut schedule = Schedule::new(&tests, &[project("", &[])]).unwrap();
        assert_eq!(schedule.width(), 2);
        assert_eq!(schedule.next(0, |_| true).unwrap().tests, [0, 1].map(|index| Turn { index, attempt: 0 }));
        assert_eq!(schedule.next(0, |_| true).unwrap().file, PathBuf::from("b"));
        assert!(schedule.next(0, |_| true).is_none() && !schedule.is_done());
        schedule.finish(None);
        schedule.finish(None);
        assert!(schedule.is_done());
    }

    #[test]
    fn leaves_a_file_to_the_worker_that_read_it() {
        let tests = ["a", "b"].map(|file| [0, 1, 2].map(|index| test(0, file, index, &format!("{file}{index}")))).concat();
        let mut schedule = Schedule::new(&tests, &[project("", &[])]).unwrap();
        assert_eq!(schedule.width(), 6);
        let mut next = |worker| schedule.next(worker, |_| true).map(|group| (group.file, group.tests[0].index));
        assert_eq!(next(1), Some(("a".into(), 0)));
        assert_eq!(next(2), Some(("b".into(), 0)));
        assert_eq!(next(1), Some(("a".into(), 1)));
        assert_eq!(next(2), Some(("b".into(), 1)));
        assert_eq!(next(2), Some(("b".into(), 2)));
        // Nothing is left of its own file, so it helps.
        assert_eq!(next(2), Some(("a".into(), 2)));
        assert_eq!(next(1), None);
    }

    #[test]
    fn waits_for_dependencies_and_their_retries() {
        let projects = [project("app", &["setup"]), project("setup", &[])];
        let tests = [test(0, "app", 0, "app"), test(1, "setup", 0, "setup")];
        let mut schedule = Schedule::new(&tests, &projects).unwrap();
        let setup = schedule.next(0, |_| true).unwrap();
        assert_eq!(setup.project, 1);
        assert!(schedule.next(0, |_| true).is_none());
        schedule.finish(Some(Group { tests: vec![Turn { index: 0, attempt: 1 }], ..setup }));
        assert_eq!(schedule.next(0, |_| true).unwrap().tests[0].attempt, 1);
        schedule.finish(None);
        assert_eq!(schedule.next(0, |_| true).unwrap().project, 0);
    }

    #[test]
    fn cleans_up_last_and_whatever_happened() {
        let setup = Project { teardown: Some("cleanup".into()), ..project("setup", &[]) };
        let projects = [setup, project("cleanup", &[]), project("app", &["setup"]), project("other", &[])];
        let tests: Vec<_> = (0..4).map(|index| test(index, &index.to_string(), 0, &index.to_string())).collect();
        let mut schedule = Schedule::new(&tests, &projects).unwrap();
        let first = [schedule.next(0, |_| true).unwrap().project, schedule.next(0, |_| true).unwrap().project];
        assert_eq!(first, [0, 3]);
        schedule.finish(None);
        schedule.finish(None);
        schedule.abandon_dependents(0);
        assert_eq!(schedule.next(0, |_| true).unwrap().project, 1);
        schedule.finish(None);
        assert!(schedule.next(0, |_| true).is_none() && schedule.is_done());
    }

    #[test]
    fn refuses_impossible_dependencies() {
        assert!(Schedule::new(&[], &[project("a", &["b"]), project("b", &["a"])]).is_err());
        assert!(Schedule::new(&[], &[project("a", &["nobody"])]).is_err());
    }

    fn queue(files: &[(usize, &str)], keeps_last: bool) -> Queue {
        let tests: Vec<_> =
            files.iter().enumerate().map(|(i, (project, file))| test(*project, file, i, &i.to_string())).collect();
        let projects = [project("setup", &[]), project("main", &["setup"])];
        Queue::new(Schedule::new(&tests, &projects).unwrap(), HashSet::from(["node".into()]), keeps_last)
    }

    #[test]
    fn a_worker_goes_on_until_the_phase_is_over() {
        let queue = queue(&[(0, "a"), (0, "a"), (0, "b"), (1, "c")], false);
        let start = |worker| queue.left().schedule.next(worker, |_| true).map(|group| group.file);
        let go_on = |worker| queue.go_on(worker).map(|group| group.file);
        assert_eq!([start(1), start(2)], [Some("a".into()), Some("b".into())]);
        assert_eq!(go_on(1), Some("a".into()));
        // What waits for these has to wait for the other worker too.
        assert_eq!(go_on(1), None);
        queue.left().schedule.finish(None);
        assert_eq!(start(1), None);
        queue.left().schedule.finish(None);
        assert_eq!(start(1), Some("c".into()));
        assert!(!queue.left().schedule.is_done());
        queue.left().schedule.finish(None);
        assert!(queue.left().schedule.is_done());
    }

    #[test]
    fn a_worker_leaves_to_others_what_is_theirs() {
        let start = |queue: &Queue| queue.left().schedule.next(0, |_| true).unwrap();
        let for_node = queue(&[(0, "a"), (0, "node")], false);
        start(&for_node);
        assert_eq!(for_node.go_on(0), None);
        let kept = queue(&[(0, "a"), (0, "b"), (0, "c")], true);
        start(&kept);
        assert_eq!(kept.go_on(0).unwrap().file, PathBuf::from("b"));
        assert_eq!(kept.go_on(0), None);
        let closed = queue(&[(0, "a"), (0, "b")], false);
        start(&closed);
        closed.close();
        assert_eq!(closed.go_on(0), None);
    }
}
