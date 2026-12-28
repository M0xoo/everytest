//! Which tests run next.

use std::{
    collections::{HashMap, VecDeque},
    path::PathBuf,
};

use crate::{
    Error, Result,
    worker::{Project, Test, TestIndex},
};

/// Tests that run in order in one worker.
#[derive(Debug, Clone, PartialEq)]
pub struct Group {
    pub project: usize,
    pub file: PathBuf,
    pub tests: Vec<TestIndex>,
    pub attempt: u32,
    /// A failure stops the rest, and a retry starts over from the first test.
    pub serial: bool,
}

/// Groups in phases; a phase starts once everything its projects depend on has passed.
pub struct Schedule {
    phases: VecDeque<VecDeque<Group>>,
    running: usize,
}

impl Schedule {
    pub fn new(tests: &[Test], projects: &[Project]) -> Result<Self> {
        let levels = levels(projects)?;
        let mut phases = vec![VecDeque::new(); levels.iter().max().map_or(0, |level| level + 1)];
        let mut places: HashMap<&str, (usize, usize)> = HashMap::new();
        for test in tests {
            let phase = levels[test.project];
            let (phase, position) = *places.entry(&test.group).or_insert_with(|| {
                let group =
                    Group { project: test.project, file: test.file.clone(), tests: Vec::new(), attempt: 0, serial: test.serial };
                phases[phase].push_back(group);
                (phase, phases[phase].len() - 1)
            });
            phases[phase][position].tests.push(test.index);
        }
        phases.retain(|phase| !phase.is_empty());
        Ok(Self { phases: phases.into(), running: 0 })
    }

    /// The most groups that could ever run at once.
    pub fn width(&self) -> usize {
        self.phases.iter().map(VecDeque::len).max().unwrap_or(0)
    }

    /// Takes the first group that `fits`; `None` when none can start now.
    pub fn next(&mut self, fits: impl Fn(&Group) -> bool) -> Option<Group> {
        while self.running == 0 && self.phases.front().is_some_and(VecDeque::is_empty) {
            self.phases.pop_front();
        }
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
    pub fn finish(&mut self, again: impl IntoIterator<Item = Group>) {
        self.running -= 1;
        if let Some(phase) = self.phases.front_mut() {
            phase.extend(again);
        }
    }

    /// Gives up on phases that wait for the current one, and answers what they held.
    pub fn abandon_dependents(&mut self) -> Vec<Group> {
        self.phases.drain(1.min(self.phases.len())..).flatten().collect()
    }

    pub fn abandon_all(&mut self) -> Vec<Group> {
        self.phases.drain(..).flatten().collect()
    }

    /// Whether nothing is left to hand out.
    pub fn is_last(&self) -> bool {
        self.phases.iter().all(VecDeque::is_empty)
    }

    pub fn is_done(&self) -> bool {
        self.running == 0 && self.is_last()
    }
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
        Project { name: name.into(), dependencies: dependencies.iter().map(|&d| d.into()).collect(), browser: "chromium".into() }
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
            serial: false,
            retries: 0,
            plugins: std::collections::BTreeSet::new(),
        }
    }

    #[test]
    fn keeps_groups_together_and_in_order() {
        let tests = [test(0, "a", 0, "a"), test(0, "b", 0, "b"), test(0, "a", 1, "a")];
        let mut schedule = Schedule::new(&tests, &[project("", &[])]).unwrap();
        assert_eq!(schedule.width(), 2);
        assert_eq!(schedule.next(|_| true).unwrap().tests, [0, 1]);
        assert_eq!(schedule.next(|_| true).unwrap().file, PathBuf::from("b"));
        assert!(schedule.next(|_| true).is_none() && !schedule.is_done());
        schedule.finish([]);
        schedule.finish([]);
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
        schedule.finish([Group { attempt: 1, ..setup }]);
        assert_eq!(schedule.next(|_| true).unwrap().attempt, 1);
        schedule.finish([]);
        assert_eq!(schedule.next(|_| true).unwrap().project, 0);
    }

    #[test]
    fn refuses_impossible_dependencies() {
        assert!(Schedule::new(&[], &[project("a", &["b"]), project("b", &["a"])]).is_err());
        assert!(Schedule::new(&[], &[project("a", &["nobody"])]).is_err());
    }
}
