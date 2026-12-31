//! Which tests run next.

use std::{
    collections::{BTreeSet, HashMap, VecDeque},
    path::{Path, PathBuf},
};

use crate::{
    Error, Result,
    run::worker_count,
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

/// Groups in phases; a phase starts once everything its projects depend on has passed.
pub struct Schedule {
    phases: VecDeque<VecDeque<Batch>>,
    /// The projects that wait for each project, however indirectly.
    dependents: Vec<BTreeSet<usize>>,
    /// The projects that clean up after others.
    teardowns: BTreeSet<usize>,
    /// How many groups of each project run, and how many may.
    running: Vec<(usize, usize)>,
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
        Ok(Self { phases, dependents, teardowns, running })
    }

    /// The most groups that could ever run at once.
    pub fn width(&self) -> usize {
        self.phases.iter().map(|phase| self.startable(phase, |_| true)).max().unwrap_or(0)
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
        let mut waiting = vec![0; self.running.len()];
        let like = phase.iter().filter(|batch| is_like(batch.file()));
        like.flat_map(|batch| &batch.groups).for_each(|group| waiting[group.project] += 1);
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
        while self.is_idle() && self.phases.front().is_some_and(VecDeque::is_empty) {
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
        self.is_idle() && self.is_last()
    }

    fn is_idle(&self) -> bool {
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
}
