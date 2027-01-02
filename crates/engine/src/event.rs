//! Turns what the engine knows into the events of a run.

use std::{
    collections::HashMap,
    hash::{BuildHasher, RandomState},
    mem::take,
    path::{Component, Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use base64::{Engine, prelude::BASE64_STANDARD};
use everytest_protocol::mask::Mask;
use tokio::{process::Command, sync::OnceCell};

pub use everytest_protocol::event::{Annotation, Area, Attachment, Event, Listed, Problem, Run, Seen, Shown, VERSION};

use crate::worker::{FromWorker, PageView, Screen, Step, StepBegan, StepEnded, SubjectView, Test, TestResult};

pub fn listed(test: &Test, project: &str) -> Listed {
    Listed {
        id: test.id.clone(),
        project: project.to_owned(),
        file: test.file.clone(),
        line: test.line,
        titles: test.titles.clone(),
        plugins: test.plugins.iter().map(|need| need.plugin.clone()).collect(),
        round: test.round,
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
        missing: page.missing,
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

/// What a worker tells of a test while it runs, if this is about that.
pub fn meanwhile(test: &str, message: FromWorker) -> Option<Event> {
    let test = test.to_owned();
    Some(match message {
        FromWorker::StepBegan(StepBegan { step, parent, title, kind, start, .. }) => {
            Event::StepBegan { test, step, parent, title, kind, start, file: None, line: None }
        }
        FromWorker::StepEnded(StepEnded { step, duration, error, kept, .. }) => {
            Event::StepEnded { test, step, duration, title: None, error, kept }
        }
        FromWorker::Screen(Screen { at, picture, .. }) => Event::Screen { test, at, shows: Shown::Picture(picture) },
        _ => return None,
    })
}

/// What happened in a test whose worker only tells it at the end, in the order it did.
pub fn afterwards(test: &str, result: &mut TestResult) -> Vec<Event> {
    fn add(test: &str, steps: &[Step], parent: u64, last: &mut u64, events: &mut Vec<Event>) {
        for step in steps {
            *last += 1;
            let number = *last;
            events.push(Event::StepBegan {
                test: test.to_owned(),
                step: number,
                parent,
                title: step.title.clone(),
                kind: step.kind.clone(),
                start: step.start,
                file: step.location.as_ref().map(|at| at.file.clone()),
                line: step.location.as_ref().map(|at| at.line),
            });
            add(test, &step.steps, number, last, events);
            if !step.unfinished {
                let (duration, error, kept) = (step.duration, step.error.clone(), step.kept);
                events.push(Event::StepEnded { test: test.to_owned(), step: number, duration, title: None, error, kept });
            }
        }
    }
    let mut events = Vec::new();
    if !result.is_told {
        add(test, &result.steps, 0, &mut 0, &mut events);
    }
    let views = result.page.as_deref_mut().map(of_page).into_iter().chain(result.views.iter_mut().map(of_subject));
    events.extend(views.map(|view| Event::Seen { test: test.to_owned(), view }));
    events
}

/// What there is to say about a run before it starts, for whoever asks first. What it is called is known at once.
pub struct Known {
    pub id: String,
    /// Milliseconds since 1970.
    pub started: u64,
    run: OnceCell<Run>,
}

impl Default for Known {
    fn default() -> Self {
        let started = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
        Self {
            id: format!("{:016x}", RandomState::new().hash_one((started, std::process::id()))),
            started: u64::try_from(started.as_millis()).unwrap_or_default(),
            run: OnceCell::new(),
        }
    }
}

impl Known {
    /// The run is one of the project in `root`.
    pub async fn run(&self, root: PathBuf, env: HashMap<String, String>) -> &Run {
        self.run.get_or_init(|| about(self.id.clone(), self.started, root, env)).await
    }

    pub fn get(&self) -> Option<&Run> {
        self.run.get()
    }
}

/// What there is to say about a run of the project in `root` before it starts.
pub async fn run(root: PathBuf, env: HashMap<String, String>) -> Run {
    let Known { id, started, .. } = Known::default();
    about(id, started, root, env).await
}

async fn about(id: String, started: u64, root: PathBuf, env: HashMap<String, String>) -> Run {
    // To start a process takes a while, so each gets a thread.
    let ask = |arguments: &'static [&str]| {
        let root = root.clone();
        async move { tokio::spawn(async move { git(&root, arguments).await }).await.ok().flatten() }
    };
    let (place, message, remote) = tokio::join!(
        ask(&["rev-parse", "--show-prefix", "HEAD", "--symbolic-full-name", "HEAD"]),
        ask(&["log", "-1", "--format=%s"]),
        ask(&["config", "--get", "remote.origin.url"]),
    );
    let known = |name: &str| env.get(name).filter(|value| !value.is_empty()).cloned();
    let mut place = place.as_deref().into_iter().flat_map(str::lines);
    let (folder, commit) = (place.next(), place.next());
    let branch = match place.next() {
        Some(name) => name.strip_prefix("refs/heads/").map(ToOwned::to_owned),
        // Nothing is committed yet.
        None => git(&root, &["symbolic-ref", "--short", "HEAD"]).await,
    };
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
        id,
        started,
        root,
        project,
        branch: branch.or_else(checked_out),
        message: message.filter(|message| !message.is_empty()),
        commit: commit.map(ToOwned::to_owned),
        pull: pull(known),
        machine: machine(),
        person: known("GITHUB_ACTOR").or_else(|| known("USER")).or_else(|| known("USERNAME")),
        agent: first(&agents),
        ci: first(&services),
    }
}

/// The address of the pull request that a service tests.
fn pull(known: impl Fn(&str) -> Option<String>) -> Option<String> {
    if let (Some(project), Some(number)) = (known("CI_MERGE_REQUEST_PROJECT_URL"), known("CI_MERGE_REQUEST_IID")) {
        return Some(format!("{project}/-/merge_requests/{number}"));
    }
    let reference = known("GITHUB_REF")?;
    let number = reference.strip_prefix("refs/pull/")?.split('/').next()?;
    Some(format!("{}/{}/pull/{number}", known("GITHUB_SERVER_URL")?, known("GITHUB_REPOSITORY")?))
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
        Event::Ended { errors, attachments, .. } => {
            let files = attachments.iter_mut().filter_map(|attachment| attachment.path.as_mut());
            errors.iter_mut().filter_map(|error| error.file.as_mut()).chain(files).for_each(localize);
        }
        _ => {}
    }
}

/// Hides secrets in what `event` says.
pub fn clean(event: &mut Event, mask: &Mask) {
    let clean = |said: &mut String| mask.clean(said);
    match event {
        Event::Found { tests } => tests.iter_mut().flat_map(|test| &mut test.titles).for_each(clean),
        Event::StepBegan { title, .. } => clean(title),
        Event::StepEnded { title, error, .. } => title.iter_mut().chain(error).for_each(clean),
        Event::Screen { shows: Shown::Text(said), .. } | Event::Printed { text: said, .. } => clean(said),
        Event::Request { url, error, .. } => [url].into_iter().chain(error).for_each(clean),
        Event::Seen { view, .. } => {
            let Seen { title, url, lines, similar, .. } = view;
            [title].into_iter().chain(url).chain(lines).chain(similar).for_each(clean);
        }
        Event::Ended { errors, page_errors, annotations, attachments, .. } => {
            errors.iter_mut().flat_map(|error| [&mut error.message].into_iter().chain(&mut error.snippet)).for_each(clean);
            page_errors.iter_mut().for_each(clean);
            annotations.iter_mut().filter_map(|note| note.description.as_mut()).for_each(clean);
            for attachment in attachments {
                clean(&mut attachment.name);
                if let Some(body) = &mut attachment.body
                    && let Some(mut text) = BASE64_STANDARD.decode(&*body).ok().and_then(|bytes| String::from_utf8(bytes).ok())
                {
                    clean(&mut text);
                    *body = BASE64_STANDARD.encode(text);
                }
            }
        }
        Event::Finished { problem, .. } => problem.iter_mut().for_each(clean),
        _ => {}
    }
}

fn local(file: &Path, root: &Path) -> PathBuf {
    let Ok(inside) = file.strip_prefix(root) else { return file.to_owned() };
    if cfg!(unix) {
        return inside.to_owned();
    }
    let parts = inside.components().map(Component::as_os_str).map(|part| part.to_string_lossy());
    parts.collect::<Vec<_>>().join("/").into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn says_which_commit_of_which_branch_it_runs() {
        let root = std::env::temp_dir().join(format!("everytest-event-{}", std::process::id()));
        let inside = root.join("apps/shop");
        std::fs::create_dir_all(&inside).unwrap();
        let said = async || {
            let Run { project, branch, message, commit, .. } = run(inside.clone(), HashMap::new()).await;
            (project, branch, message, commit)
        };
        let some = |text: &str| Some(text.to_owned());
        let commit = ["-c", "user.name=a", "-c", "user.email=a@b.test", "commit", "-q", "--allow-empty", "-m", "First"];

        git(&root, &["init", "-q", "-b", "fix/cart"]).await.unwrap();
        git(&root, &["config", "remote.origin.url", "git@github.com:owner/name.git"]).await.unwrap();
        let project = some("github.com/owner/name/apps/shop");
        assert_eq!(said().await, (some("github.com/owner/name"), some("fix/cart"), None, None));
        git(&root, &commit).await.unwrap();
        let head = git(&root, &["rev-parse", "HEAD"]).await;
        assert_eq!(said().await, (project.clone(), some("fix/cart"), some("First"), head.clone()));
        git(&root, &["checkout", "-q", "--detach"]).await.unwrap();
        assert_eq!(said().await, (project, None, some("First"), head));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn knows_the_pull_request_of_a_service() {
        let of = |given: &[(&str, &str)]| {
            pull(|name| given.iter().find(|(known, _)| *known == name).map(|(_, value)| (*value).into()))
        };
        let github = [("GITHUB_SERVER_URL", "https://github.com"), ("GITHUB_REPOSITORY", "owner/name")];
        let [server, repository] = github;
        let address = Some("https://github.com/owner/name/pull/12".into());
        assert_eq!(of(&[server, repository, ("GITHUB_REF", "refs/pull/12/merge")]), address);
        assert_eq!(of(&[server, repository, ("GITHUB_REF", "refs/heads/main")]), None);
        let gitlab = [("CI_MERGE_REQUEST_PROJECT_URL", "https://gitlab.com/owner/name"), ("CI_MERGE_REQUEST_IID", "7")];
        assert_eq!(of(&gitlab).as_deref(), Some("https://gitlab.com/owner/name/-/merge_requests/7"));
    }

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
}
