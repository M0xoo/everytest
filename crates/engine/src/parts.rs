//! What each machine runs when several share a run.

use std::{
    collections::HashMap,
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    time::Duration,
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

/// The names of all tests, those that run in one worker together.
pub fn together(tests: &[Test], projects: &[Project], root: &Path) -> Vec<Vec<String>> {
    let mut places: HashMap<&str, usize> = HashMap::new();
    let mut entries: Vec<Vec<String>> = Vec::new();
    for test in tests {
        let place = *places.entry(&test.group).or_insert(entries.len());
        if place == entries.len() {
            entries.push(Vec::new());
        }
        entries[place].push(name(test, projects, root));
    }
    entries
}

/// The names of what runs in one worker. One without any gives up what has not begun, and `None` is the end.
pub type Line = Option<Vec<String>>;

/// The list of what this machine runs, which grows during the run: on each line the names, as JSON, of what runs in one
/// worker. After an empty one nothing comes.
pub struct Given {
    list: PathBuf,
    read: u64,
}

impl Given {
    pub fn new(list: PathBuf) -> Self {
        Self { list, read: 0 }
    }

    /// Waits for new lines.
    pub async fn more(&mut self) -> Result<Vec<Line>> {
        loop {
            let lines = self.lines()?;
            if !lines.is_empty() {
                return Ok(lines);
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    fn lines(&mut self) -> Result<Vec<Line>> {
        let mut new = Vec::new();
        let mut read = || {
            let mut list = std::fs::File::open(&self.list)?;
            list.seek(SeekFrom::Start(self.read))?;
            list.read_to_end(&mut new)
        };
        read().map_err(Error::io(format!("cannot read {}", self.list.display())))?;
        // The last one may be half written.
        new.truncate(new.iter().rposition(|byte| *byte == b'\n').map_or(0, |end| end + 1));
        self.read += new.len() as u64;
        let line = |line: &[u8]| {
            let is_wrong = |error| Error::Setup(format!("{} is no list of tests: {error}", self.list.display()));
            if line.is_empty() { Ok(None) } else { serde_json::from_slice(line).map(Some).map_err(is_wrong) }
        };
        new.split_inclusive(|byte| *byte == b'\n').map(|with_end| line(&with_end[..with_end.len() - 1])).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test(title: &str, group: &str, round: usize) -> Test {
        Test { file: "/shop/a.ts".into(), titles: vec![title.into()], group: group.into(), round, ..Test::default() }
    }

    #[test]
    fn names_do_not_depend_on_the_machine() {
        let projects =
            [Project { name: "web".into(), dependencies: Vec::new(), teardown: None, browser: "chromium".into(), workers: None }];
        let tests = [test("one", "g", 0), test("two", "g", 0), test("one", "again", 1)];
        assert_eq!(
            together(&tests, &projects, Path::new("/shop")),
            [vec!["web › a.ts › one", "web › a.ts › two"], vec!["web › a.ts › one › 2"]]
        );
    }

    #[tokio::test]
    async fn reads_a_list_that_grows() {
        let folder = std::env::temp_dir().join(format!("everytest-given-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let list = folder.join("list");
        let mut given = Given::new(list.clone());
        std::fs::write(&list, "[\"a\",\"b\"]\n[\"c").unwrap();
        assert_eq!(given.more().await.unwrap(), [Some(vec!["a".to_owned(), "b".to_owned()])]);
        assert!(given.lines().unwrap().is_empty());
        std::fs::write(&list, "[\"a\",\"b\"]\n[\"c\"]\n\n").unwrap();
        assert_eq!(given.more().await.unwrap(), [Some(vec!["c".to_owned()]), None]);
        std::fs::remove_dir_all(folder).unwrap();
    }
}
