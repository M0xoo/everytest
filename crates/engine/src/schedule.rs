//! Which tests run next.

use std::{
    collections::{BTreeSet, HashMap, HashSet, VecDeque},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use crate::{
    Error, Result, formats,
    run::worker_count,
    worker::{Project, Test, TestIndex, Turn, WorkerId},
};

/// Tests that run in order in one worker.
#[derive(Debug, Clone, PartialEq)]
pub struct Group {
    pub project: usize,
    pub file: PathBuf,
    pub tests: Vec<Turn>,
}

/// The groups of one file that nobody took yet.
#[derive(Clone, Debug)]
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

    /// Takes the next group for one of our own workers, whose last one, of this project, is over and passed. Without a next
    /// one, that is still to be reported with [`Schedule::finish`].
    pub fn go_on(&self, worker: WorkerId, project: usize) -> Option<Group> {
        let Left { schedule, for_node, keeps_last } = &mut *self.left();
        // The next one may need its place.
        schedule.running[project].0 -= 1;
        let is_ours = |file: &Path| !for_node.contains(file) && formats::run_by(file).is_none();
        let may_go_on = !*keeps_last || schedule.waiting(|_| true) > 1;
        let group = may_go_on.then(|| schedule.next(worker, is_ours)).flatten();
        if group.is_none() {
            schedule.running[project].0 += 1;
        }
        group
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
    /// How many groups of each project run, and how many may.
    running: Vec<(usize, usize)>,
    held: Option<Held>,
}

/// What waits until somebody says what of it runs here. The last phase before it takes in what does.
#[derive(Debug)]
struct Held {
    groups: Vec<Group>,
    /// The phases after it.
    then: Vec<VecDeque<Batch>>,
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
        let limits =
            projects.iter().map(|project| project.workers.as_deref().map_or(Ok(usize::MAX), |asked| worker_count(Some(asked))));
        let running = limits.map(|limit| Ok((0, limit?))).collect::<Result<_>>()?;
        Ok(Self { phases, dependents, teardowns, running, held: None })
    }

    /// The most groups that could ever run at once.
    pub fn width(&self) -> usize {
        let held =
            self.held.as_ref().map_or(0, |held| self.room(held.groups.iter().map(|group| (group.project, group.tests.len()))));
        self.phases.iter().map(|phase| self.startable(phase, |_| true)).max().unwrap_or(0).max(held)
    }

    /// Holds back all but the projects that are `needed`, until [`Self::give`] says what of it runs here.
    pub fn hold(&mut self, needed: &BTreeSet<usize>) {
        let mut held = Held { groups: Vec::new(), then: Vec::new() };
        for mut phase in std::mem::take(&mut self.phases) {
            held.groups.extend(phase.iter().flat_map(|batch| &batch.groups).filter(|g| !needed.contains(&g.project)).cloned());
            let mut last = phase.clone();
            retain(&mut phase, |group| needed.contains(&group.project) && !self.teardowns.contains(&group.project));
            retain(&mut last, |group| needed.contains(&group.project) && self.teardowns.contains(&group.project));
            self.phases.extend([phase].into_iter().filter(|phase| !phase.is_empty()));
            held.then.extend([last].into_iter().filter(|phase| !phase.is_empty()));
        }
        self.phases.push_back(VecDeque::new());
        self.held = Some(held);
    }

    /// Lets tests that were held back run, in one worker. Those that were given up are left out.
    pub fn give(&mut self, project: usize, file: &Path, tests: &[TestIndex]) {
        let (Some(held), Some(phase)) = (&mut self.held, self.phases.back_mut()) else { return };
        let mut given = Vec::new();
        for group in held.groups.iter_mut().filter(|group| group.project == project && group.file == file) {
            given.extend(group.tests.extract_if(.., |turn| tests.contains(&turn.index)));
        }
        held.groups.retain(|group| !group.tests.is_empty());
        if given.is_empty() {
            return;
        }
        let group = Group { project, file: file.to_owned(), tests: given };
        match phase.iter_mut().find(|batch| batch.groups[0].project == project && batch.file() == file) {
            Some(batch) => batch.groups.push_back(group),
            None => phase.push_back(Batch { groups: [group].into(), reader: None }),
        }
    }

    /// Drops what is still held back, as nothing more is given.
    pub fn give_no_more(&mut self) {
        if let Some(held) = self.held.take() {
            self.phases.extend(held.then);
            self.advance();
        }
    }

    /// Takes a group for a worker from a file that `fits`; `None` when none can start now. Reading a file takes time, so a
    /// worker stays with the one it has, then takes one that nobody has, and only then helps another worker.
    pub fn next(&mut self, worker: WorkerId, fits: impl Fn(&Path) -> bool) -> Option<Group> {
        let phase = self.phases.front_mut()?;
        let running = &self.running;
        let is_free = |batch: &Batch| running[batch.groups[0].project].0 < running[batch.groups[0].project].1;
        let mut best = None;
        for (index, batch) in phase.iter().enumerate() {
            let rank = batch.reader.map_or(1, |reader| if reader == worker { 0 } else { 2 });
            // Of thousands of files only a few are asked whether they fit.
            if best.is_none_or(|(least, _)| rank < least) && is_free(batch) && fits(batch.file()) {
                best = Some((rank, index));
            }
        }
        let (_, index) = best?;
        let batch = &mut phase[index];
        batch.reader.get_or_insert(worker);
        let group = batch.groups.pop_front()?;
        if batch.groups.is_empty() {
            phase.remove(index);
        }
        self.running[group.project].0 += 1;
        Some(group)
    }

    /// How many of the groups that can start now are from files like this.
    pub fn waiting(&self, is_like: impl Fn(&Path) -> bool) -> usize {
        self.phases.front().map_or(0, |phase| self.startable(phase, is_like))
    }

    fn startable(&self, phase: &VecDeque<Batch>, is_like: impl Fn(&Path) -> bool) -> usize {
        let like = phase.iter().filter(|batch| is_like(batch.file()));
        self.room(like.flat_map(|batch| &batch.groups).map(|group| (group.project, 1)))
    }

    /// How many of so many groups of these projects can run beside those that do.
    fn room(&self, groups: impl Iterator<Item = (usize, usize)>) -> usize {
        let mut waiting = vec![0; self.running.len()];
        groups.for_each(|(project, count)| waiting[project] += count);
        waiting.into_iter().zip(&self.running).map(|(groups, (running, limit))| groups.min(limit - running)).sum()
    }

    /// Reports a taken group of a project as over, with what still has to run because of it.
    pub fn finish(&mut self, project: usize, again: Option<Group>) {
        self.running[project].0 -= 1;
        if let Some(phase) = self.phases.front_mut() {
            again.into_iter().for_each(|group| phase.push_front(Batch { groups: [group].into(), reader: None }));
        }
        self.advance();
    }

    /// Goes on to the next phase that has something to do once the current one is over.
    fn advance(&mut self) {
        let last = usize::from(self.held.is_some());
        while self.is_quiet() && self.phases.len() > last && self.phases.front().is_some_and(VecDeque::is_empty) {
            self.phases.pop_front();
        }
    }

    /// Gives up on what waits for a project that failed.
    pub fn abandon_dependents(&mut self, failed: usize) {
        for phase in &mut self.phases {
            retain(phase, |group| !self.dependents[failed].contains(&group.project));
        }
        if let Some(held) = &mut self.held {
            held.groups.retain(|group| !self.dependents[failed].contains(&group.project));
        }
        self.advance();
    }

    /// Gives up on everything but what cleans up.
    pub fn abandon_all(&mut self) {
        for phase in &mut self.phases {
            retain(phase, |group| self.teardowns.contains(&group.project));
        }
        self.give_no_more();
        self.advance();
    }

    /// Whether everything that was given is over, and more may come.
    pub fn is_idle(&self) -> bool {
        self.held.is_some() && self.is_quiet() && self.phases.iter().all(VecDeque::is_empty)
    }

    /// Whether nothing is left to hand out.
    pub fn is_last(&self) -> bool {
        self.held.is_none() && self.phases.iter().all(VecDeque::is_empty)
    }

    pub fn is_done(&self) -> bool {
        self.is_quiet() && self.is_last()
    }

    fn is_quiet(&self) -> bool {
        self.running.iter().all(|(running, _)| *running == 0)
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

/// The projects that wait for one, however indirectly.
pub fn dependents(index: usize, projects: &[Project]) -> BTreeSet<usize> {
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
            workers: None,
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
        schedule.finish(0, None);
        schedule.finish(0, None);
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
        schedule.finish(1, Some(Group { tests: vec![Turn { index: 0, attempt: 1 }], ..setup }));
        assert_eq!(schedule.next(0, |_| true).unwrap().tests[0].attempt, 1);
        schedule.finish(1, None);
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
        schedule.finish(0, None);
        schedule.finish(3, None);
        schedule.abandon_dependents(0);
        assert_eq!(schedule.next(0, |_| true).unwrap().project, 1);
        schedule.finish(1, None);
        assert!(schedule.next(0, |_| true).is_none() && schedule.is_done());
    }

    #[test]
    fn runs_what_it_is_given_between_what_all_need() {
        let setup = Project { teardown: Some("cleanup".into()), ..project("setup", &[]) };
        let projects = [setup, project("cleanup", &[]), project("app", &["setup"]), project("other", &[])];
        let mut tests = vec![test(0, "setup", 0, "setup"), test(1, "cleanup", 0, "cleanup"), test(3, "other", 0, "other")];
        tests.extend([0, 1, 2].map(|index| test(2, "app", index, "app")));
        let schedule = || {
            let mut schedule = Schedule::new(&tests, &projects).unwrap();
            schedule.hold(&[0, 1].into());
            schedule
        };
        let mut next = schedule();
        assert_eq!(next.width(), 4);
        // Given before its turn.
        next.give(2, Path::new("app"), &[0, 2]);
        assert_eq!(next.next(0, |_| true).unwrap().project, 0);
        assert!(next.next(0, |_| true).is_none());
        next.finish(0, None);
        assert_eq!(next.next(0, |_| true).unwrap().tests, [0, 2].map(|index| Turn { index, attempt: 0 }));
        next.finish(2, None);
        assert!(next.next(0, |_| true).is_none() && next.is_idle() && !next.is_done() && !next.is_last());
        next.give(3, Path::new("other"), &[0]);
        next.give(3, Path::new("other"), &[0]);
        assert_eq!(next.next(0, |_| true).unwrap().project, 3);
        next.give_no_more();
        assert!(next.next(0, |_| true).is_none());
        next.finish(3, None);
        assert_eq!(next.next(0, |_| true).unwrap().project, 1);
        next.finish(1, None);
        assert!(next.is_done());

        let mut failed = schedule();
        failed.next(0, |_| true).unwrap();
        failed.abandon_dependents(0);
        failed.finish(0, None);
        failed.give(2, Path::new("app"), &[0]);
        failed.give(3, Path::new("other"), &[0]);
        assert_eq!(failed.next(0, |_| true).unwrap().project, 3);
        failed.abandon_all();
        failed.finish(3, None);
        assert_eq!(failed.next(0, |_| true).unwrap().project, 1);
    }

    #[test]
    fn keeps_to_the_workers_of_a_project() {
        let projects = [Project { workers: Some("2".into()), ..project("few", &[]) }, project("many", &[])];
        let tests: Vec<_> = (0..6).map(|index| test(index / 3, &index.to_string(), 0, &index.to_string())).collect();
        let mut schedule = Schedule::new(&tests, &projects).unwrap();
        assert_eq!((schedule.width(), schedule.waiting(|_| true)), (5, 5));
        let started: Vec<_> = std::iter::from_fn(|| schedule.next(0, |_| true)).map(|group| group.project).collect();
        assert_eq!((started, schedule.waiting(|_| true)), (vec![0, 0, 1, 1, 1], 0));
        schedule.finish(1, None);
        assert!(schedule.next(0, |_| true).is_none());
        schedule.finish(0, None);
        assert_eq!((schedule.waiting(|_| true), schedule.next(0, |_| true).unwrap().project), (1, 0));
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
        let go_on = |worker| queue.go_on(worker, 0).map(|group| group.file);
        assert_eq!([start(1), start(2)], [Some("a".into()), Some("b".into())]);
        assert_eq!(go_on(1), Some("a".into()));
        // What waits for these has to wait for the other worker too.
        assert_eq!(go_on(1), None);
        queue.left().schedule.finish(0, None);
        assert_eq!(start(1), None);
        queue.left().schedule.finish(0, None);
        assert_eq!(start(1), Some("c".into()));
        assert!(!queue.left().schedule.is_done());
        queue.left().schedule.finish(1, None);
        assert!(queue.left().schedule.is_done());
    }

    #[test]
    fn a_worker_leaves_to_others_what_is_theirs() {
        let start = |queue: &Queue| queue.left().schedule.next(0, |_| true).unwrap();
        let for_node = queue(&[(0, "a"), (0, "node")], false);
        start(&for_node);
        assert_eq!(for_node.go_on(0, 0), None);
        let kept = queue(&[(0, "a"), (0, "b"), (0, "c")], true);
        start(&kept);
        assert_eq!(kept.go_on(0, 0).unwrap().file, PathBuf::from("b"));
        assert_eq!(kept.go_on(0, 0), None);
        let closed = queue(&[(0, "a"), (0, "b")], false);
        start(&closed);
        closed.close();
        assert_eq!(closed.go_on(0, 0), None);
    }
    #[test]
    fn a_worker_that_goes_on_keeps_to_the_workers_of_a_project() {
        let projects = [Project { workers: Some("1".into()), ..project("few", &[]) }, project("many", &[])];
        let tests = [test(0, "a", 0, "a"), test(0, "b", 0, "b"), test(1, "c", 0, "c"), test(1, "d", 0, "d")];
        let queue = Queue::new(Schedule::new(&tests, &projects).unwrap(), HashSet::new(), false);
        let start = |worker| queue.left().schedule.next(worker, |_| true).map(|group| group.file);
        let go_on = |worker, project| queue.go_on(worker, project).map(|group| group.file);
        assert_eq!([start(1), start(2)], [Some("a".into()), Some("c".into())]);
        // The one place of the first project is taken, until its own worker is done.
        assert_eq!(go_on(2, 1), Some("d".into()));
        assert_eq!(go_on(2, 1), None);
        assert_eq!(go_on(1, 0), Some("b".into()));
        assert_eq!(go_on(1, 0), None);
        queue.left().schedule.finish(0, None);
        queue.left().schedule.finish(1, None);
        assert!(queue.left().schedule.is_done());
    }
}
