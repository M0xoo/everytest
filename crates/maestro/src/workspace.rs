//! Which flows a folder has.

use std::{
    fs,
    path::{Path, PathBuf},
};

use crate::{is_flow, yaml};

#[derive(Debug, Default)]
pub struct Workspace {
    pub flows: Vec<PathBuf>,
    pub include_tags: Vec<String>,
    pub exclude_tags: Vec<String>,
}

/// The flows of a folder: those directly in it, unless its `config.yaml` says something else.
pub fn workspace(folder: &Path) -> Workspace {
    let is_config = |path: &Path| path.file_stem().is_some_and(|name| name == "config");
    let config = ["config.yaml", "config.yml"].iter().find_map(|name| fs::read_to_string(folder.join(name)).ok());
    let config = config.and_then(|source| yaml::read(&source).ok()?.into_iter().next());
    let texts = |name: &str| -> Vec<String> {
        let list = config.as_ref().and_then(|config| config.get(name));
        list.map(yaml::Node::items).unwrap_or_default().iter().filter_map(|item| item.text().map(ToOwned::to_owned)).collect()
    };
    let mut patterns = texts("flows");
    if patterns.is_empty() {
        patterns.push("*".to_owned());
    }
    let mut files = Vec::new();
    collect(folder, &mut files);
    files.retain(|path| {
        let local = path.strip_prefix(folder).unwrap_or(path).to_string_lossy();
        let fits = |pattern: &String| {
            let pattern = pattern.trim_start_matches("./").trim_end_matches('/');
            let is_folder = folder.join(pattern).is_dir();
            fits(pattern.as_bytes(), local.as_bytes()) || is_folder && fits(format!("{pattern}/*").as_bytes(), local.as_bytes())
        };
        !is_config(path) && patterns.iter().any(fits)
    });
    files.sort();
    Workspace { flows: files, include_tags: texts("includeTags"), exclude_tags: texts("excludeTags") }
}

fn collect(folder: &Path, files: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect(&path, files);
        } else if is_flow(&path) {
            files.push(path);
        }
    }
}

/// Whether a path is like a pattern, in which `**` stands for any folders and `*` for a part of one name.
fn fits(pattern: &[u8], path: &[u8]) -> bool {
    match pattern {
        [] => path.is_empty(),
        [b'*', b'*', b'/', rest @ ..] => {
            fits(rest, path) || path.iter().enumerate().any(|(at, byte)| *byte == b'/' && fits(rest, &path[at + 1..]))
        }
        [b'*', b'*', rest @ ..] => (0..=path.len()).any(|at| fits(rest, &path[at..])),
        [b'*', rest @ ..] => {
            let name = path.iter().position(|byte| *byte == b'/').unwrap_or(path.len());
            (0..=name).any(|at| fits(rest, &path[at..]))
        }
        [b'?', rest @ ..] => path.first().is_some_and(|byte| *byte != b'/') && fits(rest, &path[1..]),
        [first, rest @ ..] => path.first() == Some(first) && fits(rest, &path[1..]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_globs() {
        let fits = |pattern: &str, path: &str| fits(pattern.as_bytes(), path.as_bytes());
        assert!(fits("*", "a.yaml") && !fits("*", "sub/a.yaml"));
        assert!(fits("sub/*", "sub/a.yaml") && !fits("sub/*", "sub/more/a.yaml"));
        assert!(fits("**", "sub/more/a.yaml") && fits("**/a.yaml", "a.yaml") && fits("**/a.yaml", "x/y/a.yaml"));
    }
}
