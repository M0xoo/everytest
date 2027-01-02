//! Hands a proven repair to the plugin that shows it to people, such as a pull request.

use std::{
    fmt::Write as _,
    path::{Path, PathBuf},
    time::Duration,
};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use everytest_engine::{
    Error, Result,
    plugin::{Plugin, locate, received},
};
use everytest_protocol::{
    Method, SessionId,
    connection::Target,
    from_json,
    publisher::{Change, KIND, PROPOSE, Proposal, Proposed, State},
};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use tokio::time::timeout;

use crate::{
    case::{Case, Cause, clean},
    copy::{Copy, git, git_text},
    prove::Proof,
};

/// How long a publisher may take for each thing it is asked.
const PATIENCE: Duration = Duration::from_secs(300);
/// How much of a commit or a test is in the name of a branch.
const SHORT: usize = 10;

/// Who is asked to propose a repair: a plugin, by its name or its path.
pub struct Publisher {
    pub name: String,
    pub options: Map<String, Value>,
}

/// A publisher that is ready.
pub struct Desk {
    name: String,
    plugin: Plugin,
    session: SessionId,
    top: PathBuf,
    /// The commit that is repaired.
    base: String,
    onto: Option<String>,
}

impl Desk {
    /// Sees before an agent is paid for its work whether anything could be proposed.
    pub async fn open(publisher: &Publisher, directory: &Path) -> Result<Self> {
        let Publisher { name, options } = publisher;
        let top = PathBuf::from(git_text(directory, &["rev-parse", "--show-toplevel"])?);
        if !git(&top, &["status", "--porcelain", "--untracked-files=no"])?.is_empty() {
            return Err(Error::Setup(
                "there are changes that are not committed, and a repair is proposed for a commit".to_owned(),
            ));
        }
        let program = locate(name, directory).ok_or_else(|| Error::Setup(format!("there is no plugin \"{name}\"")))?;
        let plugin = Plugin::start(&program, name).await?;
        if !plugin.manifest.kinds.iter().any(|kind| kind == KIND) {
            return Err(Error::Setup(format!("the plugin {name} proposes nothing: `{KIND}` is not among its `kinds`")));
        }
        let refused = |error| Error::Setup(format!("the plugin {name}: {error}"));
        plugin.manifest.accepts(options.keys()).map_err(refused)?;
        let target = Target { directory: directory.to_owned(), options: options.clone() };
        let opened = timeout(PATIENCE, plugin.open(&target)).await;
        let (session, _) = opened.map_err(|_| Error::Setup(format!("the plugin {name} does not begin")))?.map_err(refused)?;
        let base = git_text(&top, &["rev-parse", "HEAD"])?;
        // No branch is checked out in most runs of a CI, which its plugin knows about.
        let onto = git_text(&top, &["symbolic-ref", "--quiet", "--short", "HEAD"]).ok();
        Ok(Self { name: name.clone(), plugin, session, top, base, onto })
    }

    /// The variables that only the publisher gets.
    pub fn keeps(&self) -> &[String] {
        &self.plugin.manifest.keeps
    }

    /// Proposes what is different in `repaired`, a copy of the project in which the repair was proven.
    pub async fn propose(&self, repaired: &Copy, names: &[String], case: &Case, proof: &Proof, said: &str) -> Result<Proposed> {
        let mut files = Vec::new();
        for name in names {
            let known = git_text(&self.top, &["--literal-pathspecs", "ls-tree", &self.base, "--", name])?;
            if known.is_empty() && self.top.join(name).exists() {
                let why = format!("{} is not committed, and a repair is proposed for a commit", clean(name));
                return Ok(Proposed { state: State::Left, url: None, why });
            }
            let content = repaired.root.join(name).exists().then(|| self.as_committed(repaired, name)).transpose()?;
            let content = content.map(|content| STANDARD.encode(content));
            files.push(Change { path: name.clone(), content, executable: known.starts_with("100755") });
        }
        let (branch, family) = branch(case);
        let proposal = Proposal {
            base: self.base.clone(),
            onto: self.onto.clone(),
            branch,
            family,
            files,
            test: clean(&case.title),
            cause: case.cause.as_ref().map(|cause| clean(cause.to_string())).unwrap_or_default(),
            seen: proof.seen.iter().map(clean).collect(),
            said: said.to_owned(),
        };
        let refused = |error| Error::Setup(format!("the plugin {}: {error}", self.name));
        let answer = self.plugin.send(Method::Call, Some(self.session), Some(PROPOSE), &proposal).map_err(refused)?;
        let answer = timeout(PATIENCE, answer).await;
        let answer = answer.map_err(|_| Error::Setup(format!("the plugin {} does not answer", self.name)))?;
        let mut proposed: Proposed = from_json(received(answer).map_err(refused)?.as_deref()).map_err(refused)?;
        proposed.url = proposed.url.map(clean);
        proposed.why = clean(proposed.why);
        Ok(proposed)
    }

    /// What is in the file as Git would commit it here: on Windows, lines can end in another way in the folder.
    fn as_committed(&self, repaired: &Copy, name: &str) -> Result<Vec<u8>> {
        let ends = git_text(&self.top, &["config", "--get", "core.autocrlf"]).unwrap_or_else(|_| "false".to_owned());
        let ends = format!("core.autocrlf={ends}");
        let path = format!("--path={name}");
        let file = repaired.root.join(name).display().to_string();
        let id = git_text(&repaired.root, &["-c", &ends, "-c", "core.safecrlf=false", "hash-object", "-w", &path, "--", &file])?;
        git(&repaired.root, &["cat-file", "blob", &id])
    }

    pub async fn close(self) {
        self.plugin.tell(Method::Close, self.session);
        self.plugin.hang_up(PATIENCE).await;
    }
}

/// The branch for the repair of a test, and what those of all tests that broke with it begin with.
fn branch(case: &Case) -> (String, Option<String>) {
    // The line of a test changes with what is above it.
    let (place, title) = case.title.split_once(" › ").unwrap_or((&case.title, ""));
    let file = place.split_once(':').map_or(place, |(file, _)| file);
    let test = Sha256::digest(format!("{file}\n{title}")).iter().take(SHORT / 2).fold(String::new(), |mut text, byte| {
        let _ = write!(text, "{byte:02x}");
        text
    });
    match &case.cause {
        Some(Cause::Commit { commit, .. }) => {
            let family = format!("everytest/fix-{}-", commit.get(..SHORT).unwrap_or(commit));
            (format!("{family}{test}"), Some(family))
        }
        _ => (format!("everytest/fix-{test}"), None),
    }
}
