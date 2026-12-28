//! Turns what the engine knows into the events of a run.

use std::{
    collections::HashMap,
    hash::{BuildHasher, RandomState},
    mem::take,
    path::{Component, Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use tokio::process::Command;

pub use everytest_protocol::event::{Area, Event, Listed, Problem, Run, Seen, Shown, VERSION};

use crate::worker::{PageView, SubjectView, Test};

pub fn listed(test: &Test, project: &str) -> Listed {
    Listed {
        id: test.id.clone(),
        project: project.to_owned(),
        file: test.file.clone(),
        line: test.line,
        titles: test.titles.clone(),
        plugins: test.plugins.iter().map(|need| need.plugin.clone()).collect(),
    }
}

/// Takes what a report has no use for.
pub fn of_page(page: &mut PageView) -> Seen {
    Seen {
        name: "page".to_owned(),
        title: page.title.clone(),
        url: Some(page.url.clone()),
        size: page.size.take(),
        lines: page.outline.clone(),
        areas: take(&mut page.areas),
        similar: page.similar.clone(),
        similar_areas: take(&mut page.similar_areas),
    }
}

pub fn of_subject(subject: &mut SubjectView) -> Seen {
    Seen {
        name: subject.name.clone(),
        title: subject.view.title.clone(),
        size: subject.view.size.take(),
        lines: subject.view.lines.clone(),
        areas: take(&mut subject.view.areas),
        ..Seen::default()
    }
}

/// What there is to say about a run of the project in `root` before it starts.
pub async fn run(root: PathBuf, env: HashMap<String, String>) -> Run {
    let started = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    let (place, branch, remote) = tokio::join!(
        git(&root, &["rev-parse", "--show-prefix", "HEAD"]),
        git(&root, &["symbolic-ref", "--short", "HEAD"]),
        git(&root, &["config", "--get", "remote.origin.url"]),
    );
    let known = |name: &str| env.get(name).filter(|value| !value.is_empty()).cloned();
    let (folder, commit) = place.as_deref().and_then(|place| place.split_once('\n')).unzip();
    let project = remote.as_deref().and_then(repository).map(|repository| {
        let folder = folder.unwrap_or_default().trim_end_matches('/');
        if folder.is_empty() { repository } else { format!("{repository}/{folder}") }
    });
    // A service checks out a commit, not a branch.
    let checked_out = || known("GITHUB_HEAD_REF").or_else(|| known("GITHUB_REF_NAME")).or_else(|| known("CI_COMMIT_REF_NAME"));
    let agents = [("CLAUDECODE", "Claude Code"), ("CURSOR_AGENT", "Cursor"), ("GEMINI_CLI", "Gemini CLI")];
    let services = [("GITHUB_ACTIONS", "GitHub Actions"), ("GITLAB_CI", "GitLab CI"), ("CI", "CI")];
    let first = |names: &[(&str, &str)]| names.iter().find(|(name, _)| known(name).is_some()).map(|(_, said)| (*said).to_owned());
    Run {
        version: VERSION,
        id: format!("{:016x}", RandomState::new().hash_one((started, std::process::id()))),
        started: u64::try_from(started.as_millis()).unwrap_or_default(),
        root,
        project,
        branch: branch.or_else(checked_out),
        commit: commit.map(ToOwned::to_owned),
        machine: machine(),
        person: known("GITHUB_ACTOR").or_else(|| known("USER")).or_else(|| known("USERNAME")),
        agent: first(&agents),
        ci: first(&services),
    }
}

async fn git(root: &Path, arguments: &[&str]) -> Option<String> {
    let output = Command::new("git").arg("-C").arg(root).args(arguments).output().await.ok()?;
    let said = String::from_utf8(output.stdout).ok()?;
    output.status.success().then(|| said.trim_end().to_owned())
}

/// `github.com/owner/name` of any address git knows it by, without the password some have.
fn repository(address: &str) -> Option<String> {
    let place = match address.split_once("://") {
        Some(("file", _)) => return None,
        Some((_, rest)) => rest.to_owned(),
        None => {
            let (host, path) = address.split_once(':').filter(|(host, _)| host.len() > 1 && !host.contains('/'))?;
            format!("{host}/{path}")
        }
    };
    let (host, path) = place.split_once('/')?;
    let host = host.rsplit_once('@').map_or(host, |(_, host)| host);
    let path = path.trim_matches('/');
    Some(format!("{host}/{}", path.strip_suffix(".git").unwrap_or(path)))
}

#[cfg(unix)]
fn machine() -> Option<String> {
    let mut name = [0_u8; 256];
    // SAFETY: it writes no more than the length it gets.
    let is_known = unsafe { libc::gethostname(name.as_mut_ptr().cast(), name.len()) } == 0;
    let name = name.split(|byte| *byte == 0).next().filter(|name| is_known && !name.is_empty())?;
    String::from_utf8(name.to_vec()).ok()
}

#[cfg(not(unix))]
fn machine() -> Option<String> {
    std::env::var("COMPUTERNAME").ok()
}

/// Names files as they are called on every machine.
pub fn localize(event: &mut Event, root: &Path) {
    let localize = |file: &mut PathBuf| *file = local(file, root);
    match event {
        Event::Found { tests } => tests.iter_mut().for_each(|test| localize(&mut test.file)),
        Event::StepBegan { file, .. } => file.iter_mut().for_each(localize),
        Event::Ended { errors, .. } => errors.iter_mut().filter_map(|error| error.file.as_mut()).for_each(localize),
        _ => {}
    }
}

/// Puts `instead` where `event` says `text`, also as an address spells it.
pub fn replace(event: &mut Event, text: &str, instead: &str) {
    let replace = |said: &mut String| {
        if said.contains(text) {
            *said = said.replace(text, instead);
        }
        if said.contains(['%', '+']) {
            replace_encoded(said, text, instead);
        }
    };
    match event {
        Event::StepBegan { title, .. } => replace(title),
        Event::StepEnded { title, error, .. } => title.iter_mut().chain(error).for_each(replace),
        Event::Screen { shows: Shown::Text(said), .. } | Event::Printed { text: said, .. } => replace(said),
        Event::Request { url, error, .. } => [url].into_iter().chain(error).for_each(replace),
        Event::Seen { view, .. } => {
            let Seen { title, url, lines, similar, .. } = view;
            [title].into_iter().chain(url).chain(lines).chain(similar).for_each(replace);
        }
        Event::Ended { errors, page_errors, .. } => {
            errors.iter_mut().map(|error| &mut error.message).chain(page_errors).for_each(replace);
        }
        Event::Finished { problem, .. } => problem.iter_mut().for_each(replace),
        _ => {}
    }
}

fn replace_encoded(said: &mut String, text: &str, instead: &str) {
    let mut clean = String::new();
    let (mut at, mut from) = (0, 0);
    while at < said.len() {
        if let Some(length) = encoded(&said.as_bytes()[at..], text) {
            clean += &said[from..at];
            clean += instead;
            at += length;
            from = at;
        } else {
            at += 1;
        }
    }
    if from > 0 {
        clean += &said[from..];
        *said = clean;
    }
}

/// How long `text` is at the start of `said`, where any part of it may be percent-encoded. Browsers, forms and scripts each
/// choose others.
fn encoded(said: &[u8], text: &str) -> Option<usize> {
    let hex = |digits: &[u8]| u8::from_str_radix(str::from_utf8(digits).ok()?, 16).ok();
    let mut at = 0;
    for byte in text.bytes() {
        at += match said.get(at)? {
            b'%' if said.get(at + 1..at + 3).and_then(hex) == Some(byte) => 3,
            b'+' if byte == b' ' => 1,
            found if *found == byte => 1,
            _ => return None,
        };
    }
    (at > 0).then_some(at)
}

fn local(file: &Path, root: &Path) -> PathBuf {
    let Ok(inside) = file.strip_prefix(root) else { return file.to_owned() };
    let parts = inside.components().map(Component::as_os_str).map(|part| part.to_string_lossy());
    parts.collect::<Vec<_>>().join("/").into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_repository_is_called_the_same_however_it_was_cloned() {
        for address in [
            "https://github.com/owner/name.git",
            "https://someone:secret@github.com/owner/name",
            "ssh://git@github.com/owner/name.git",
            "git@github.com:owner/name.git",
        ] {
            assert_eq!(repository(address).as_deref(), Some("github.com/owner/name"), "{address}");
        }
        for here in ["/home/someone/name", "../name", "file:///home/someone/name", "C:\\name"] {
            assert_eq!(repository(here), None, "{here}");
        }
    }

    #[test]
    fn files_outside_of_the_project_keep_their_path() {
        let root = Path::new("/work/shop");
        assert_eq!(local(Path::new("/work/shop/tests/a.spec.ts"), root), Path::new("tests/a.spec.ts"));
        assert_eq!(local(Path::new("/work/shared/a.ts"), root), Path::new("/work/shared/a.ts"));
    }

    #[test]
    fn replaces_what_is_hidden() {
        let mut event = Event::Request {
            test: String::new(),
            start: 0.0,
            duration: 0.0,
            method: "GET".into(),
            url: "/login?password=hunter2".into(),
            kind: "document".into(),
            status: None,
            error: Some("hunter2 is wrong".into()),
        };
        replace(&mut event, "hunter2", "•••");
        let Event::Request { url, error, .. } = event else { unreachable!() };
        assert_eq!((&*url, error.as_deref()), ("/login?password=•••", Some("••• is wrong")));
    }

    #[test]
    fn replaces_what_an_address_spells_in_its_own_way() {
        let secret = "p@ß 1!";
        for spelled in ["p@ß 1!", "p%40%C3%9F%201!", "p%40%c3%9f+1%21", "p@%C3%9F%201!"] {
            let mut said = format!("/é?a=1+1&password={spelled}&b=%20ü");
            replace_encoded(&mut said, secret, "•••");
            assert_eq!(said, "/é?a=1+1&password=•••&b=%20ü", "{spelled}");
        }
        let mut other = "100%, p%40 and +".to_owned();
        replace_encoded(&mut other, secret, "•••");
        assert_eq!(other, "100%, p%40 and +");
    }
}
