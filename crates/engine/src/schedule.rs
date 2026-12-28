//! Which tests run next.

use std::{
    collections::{BTreeSet, HashMap, VecDeque},
    path::PathBuf,
};

use crate::{
    Error, Result,
    worker::{Project, Test, Turn},
};

/// Tests that run in order in one worker.
#[derive(Debug, Clone, PartialEq)]
pub struct Group {
    pub project: usize,
    pub file: PathBuf,
    pub tests: Vec<Turn>,
}

/// Groups in phases; a phase starts once everything its projects depend on has passed.
pub struct Schedule {
    phases: VecDeque<VecDeque<Group>>,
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
        phases.retain(|phase| !phase.is_empty());
        Ok(Self { phases: phases.into(), dependents, teardowns, running: 0 })
    }

    /// The most groups that could ever run at once.
    pub fn width(&self) -> usize {
        self.phases.iter().map(VecDeque::len).max().unwrap_or(0)
    }

    /// Takes the first group that `fits`; `None` when none can start now.
    pub fn next(&mut self, fits: impl Fn(&Group) -> bool) -> Option<Group> {
        let phase = self.phases.front_mut()?;
        let group = phase.remove(phase.iter().position(fits)?)?;
        self.running += 1;
        Some(group)
    }

    /// How many of the groups that can start now are like this.
    pub fn waiting(&self, is_like: impl Fn(&Group) -> bool) -> usize {
        self.phases.front().map_or(0, |phase| phase.iter().filter(|group| is_like(group)).count())
    }

    /// Reports a taken group as over, with what still has to run because of it.
    pub fn finish(&mut self, again: Option<Group>) {
        self.running -= 1;
        if let Some(phase) = self.phases.front_mut() {
            again.into_iter().for_each(|group| phase.push_front(group));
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
            phase.retain(|group| !self.dependents[failed].contains(&group.project));
        }
        self.advance();
    }

    /// Gives up on everything but what cleans up.
    pub fn abandon_all(&mut self) {
        for phase in &mut self.phases {
            phase.retain(|group| self.teardowns.contains(&group.project));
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
        Test {
            project,
            file: file.into(),
            index,
            titles: vec![],
            tags: vec![],
            line: 1,
            group: group.into(),
            is_divisible: false,
            serial: None,
            retries: 0,
            round: 0,
            plugins: std::collections::BTreeSet::new(),
        }
    }

    #[test]
    fn keeps_groups_together_and_in_order() {
        let tests = [test(0, "a", 0, "a"), test(0, "b", 0, "b"), test(0, "a", 1, "a")];
        let mut schedule = Schedule::new(&tests, &[project("", &[])]).unwrap();
        assert_eq!(schedule.width(), 2);
        assert_eq!(schedule.next(|_| true).unwrap().tests, [0, 1].map(|index| Turn { index, attempt: 0 }));
        assert_eq!(schedule.next(|_| true).unwrap().file, PathBuf::from("b"));
        assert!(schedule.next(|_| true).is_none() && !schedule.is_done());
        schedule.finish(None);
        schedule.finish(None);
        assert!(schedule.is_done());
    }

    #[test]
    fn waits_for_dependencies_and_their_retries() {
        let projects = [project("app", &["setup"]), project("setup", &[])];
        let tests = [test(0, "app", 0, "app"), test(1, "setup", 0, "setup")];
        let mut schedule = Schedule::new(&tests, &projects).unwrap();
        let setup = schedule.next(|_| true).unwrap();
        assert_eq!(setup.project, 1);
        assert!(schedule.next(|_| true).is_none());
        schedule.finish(Some(Group { tests: vec![Turn { index: 0, attempt: 1 }], ..setup }));
        assert_eq!(schedule.next(|_| true).unwrap().tests[0].attempt, 1);
        schedule.finish(None);
        assert_eq!(schedule.next(|_| true).unwrap().project, 0);
    }

    #[test]
    fn cleans_up_last_and_whatever_happened() {
        let setup = Project { teardown: Some("cleanup".into()), ..project("setup", &[]) };
        let projects = [setup, project("cleanup", &[]), project("app", &["setup"]), project("other", &[])];
        let tests: Vec<_> = (0..4).map(|index| test(index, &index.to_string(), 0, &index.to_string())).collect();
        let mut schedule = Schedule::new(&tests, &projects).unwrap();
        let first = [schedule.next(|_| true).unwrap().project, schedule.next(|_| true).unwrap().project];
        assert_eq!(first, [0, 3]);
        schedule.finish(None);
        schedule.finish(None);
        schedule.abandon_dependents(0);
        assert_eq!(schedule.next(|_| true).unwrap().project, 1);
        schedule.finish(None);
        assert!(schedule.next(|_| true).is_none() && schedule.is_done());
    }

    #[test]
    fn refuses_impossible_dependencies() {
        assert!(Schedule::new(&[], &[project("a", &["b"]), project("b", &["a"])]).is_err());
        assert!(Schedule::new(&[], &[project("a", &["nobody"])]).is_err());
    }
}
