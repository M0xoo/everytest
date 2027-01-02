//! What the command tells and does about runs on a server.

use std::{collections::HashSet, fmt::Write, time::Duration};

use everytest_engine::{Error, Result};
use reqwest::{Method, StatusCode};
use serde::{Deserialize, de::IgnoredAny};
use serde_json::Value;
use tokio::time::{Instant, sleep};

use crate::{
    api::{State, Verdict, Went},
    client::{Refused, Server, chosen, file, read},
    runs::events_in,
    story::Story,
};

/// How often it is asked whether a run is over.
const PAUSE: Duration = Duration::from_secs(2);
/// How long a server may be away in between.
const AWAY: Duration = Duration::from_secs(2 * 60);

/// A server, and what opens it.
struct Open {
    server: Server,
    proof: String,
    is_key: bool,
}

/// What is told of a run in one line. All else is passed on as it comes.
#[derive(Deserialize)]
struct Line {
    id: String,
    number: u64,
    project: String,
    branch: Option<String>,
    state: State,
    tests: usize,
    done: usize,
    failed: usize,
    why: Option<String>,
}

impl Line {
    fn read(run: &Value) -> Result<Self> {
        Self::deserialize(run).map_err(|error| Error::Setup(format!("the server says something odd about a run: {error}")))
    }

    fn text(&self) -> String {
        let (sign, state) = match self.state {
            State::Waiting => ("·", "waits"),
            State::Running => ("·", "goes on"),
            State::Passed => ("✓", "passed"),
            State::Failed => ("✗", "failed"),
            State::Stopped => ("-", "stopped"),
            State::Refused => ("-", "did not begin"),
        };
        let mut text = format!("{sign} {} #{} {}", self.id, self.number, self.project);
        if let Some(branch) = &self.branch {
            let _ = write!(text, " ({branch})");
        }
        let _ = write!(text, " {state}: {} of {} tests ran, {} failed", self.done, self.tests, self.failed);
        if let Some(why) = &self.why {
            let _ = write!(text, ". {why}");
        }
        // Whoever sent the run chose the words, and they go to a terminal.
        text.replace(char::is_control, "")
    }
}

impl Open {
    /// Opens the server at an address with the key or the sign-in that is for it.
    fn at(address: &str) -> Result<Self> {
        let server = Server::at(address)?;
        // A key only goes to the server that it is for, whoever wrote the address.
        let variable = |name| std::env::var(name).ok().filter(|value: &String| !value.is_empty());
        let named = variable("EVERYTEST_SERVER").and_then(|named| Server::at(&named).ok());
        let key = variable("EVERYTEST_KEY").filter(|_| named.is_some_and(|named| named.address == server.address));
        let is_key = key.is_some();
        let token = || read(&file().ok()?).ok()?.take(&server.address);
        let proof = key.or_else(token).ok_or_else(|| {
            let how = "`everytest login --server`, or EVERYTEST_SERVER and EVERYTEST_KEY with a key of its project";
            Error::Setup(format!("nothing here opens {}: use {how}", server.address))
        })?;
        Ok(Self { server, proof, is_key })
    }

    /// The server that `run` is on, which is its id or the address of its page, and its id.
    fn of(server: Option<&str>, run: &str) -> Result<(Self, String)> {
        // The link to one of its tests has more behind it.
        let page = run.split(['?', '#']).next().unwrap_or_default().trim_end_matches('/');
        let (place, id) = match page.rsplit_once("/runs/") {
            Some((place, id)) => (Some(place), id),
            None => (None, page),
        };
        if id.is_empty() || !id.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-')) {
            return Err(Error::Setup(format!("{run} is no run, such as r_… or https://tests.acme.com/runs/r_…")));
        }
        let open = match place {
            Some(place) => Self::at(place)?,
            None => Self::known(server)?,
        };
        Ok((open, id.to_owned()))
    }

    fn known(server: Option<&str>) -> Result<Self> {
        Self::at(&chosen(server, &read(&file()?)?)?)
    }

    async fn ask(&self, method: Method, path: &str) -> std::result::Result<Vec<u8>, Refused> {
        self.server.bytes(self.server.request(method, path).bearer_auth(&self.proof)).await
    }

    /// Says what a refusal means for whoever asked about one run.
    fn problem(&self, refused: Refused) -> Error {
        // The server does not say that there is one, to whoever may not see it.
        let is_hidden = self.is_key && refused.status == Some(StatusCode::NOT_FOUND);
        let hint = if is_hidden { ". A key only opens the runs of its own project" } else { "" };
        Error::Setup(format!("{}{hint}", refused.said))
    }

    async fn run(&self, id: &str) -> std::result::Result<Value, Refused> {
        let run = self.ask(Method::GET, &format!("/v1/runs/{id}")).await?;
        self.server.read(&run)
    }

    async fn text(&self, id: &str) -> Result<String> {
        let text = self.ask(Method::GET, &format!("/v1/runs/{id}/text")).await.map_err(|refused| self.problem(refused))?;
        let text = String::from_utf8_lossy(&text).into_owned();
        if text.trim().is_empty() {
            return Err(Error::Setup(format!("{} does not answer like a server of EveryTest", self.server.address)));
        }
        Ok(text)
    }
}

/// Prints what became of a run, whose id or address this is.
pub async fn show(server: Option<&str>, run: &str, json: bool) -> Result<()> {
    let (open, id) = Open::of(server, run)?;
    if json {
        println!("{}", open.run(&id).await.map_err(|refused| open.problem(refused))?);
    } else {
        print!("{}", open.text(&id).await?);
    }
    Ok(())
}

/// Prints the last runs of `of`, an account or one of its projects.
pub async fn runs(server: Option<&str>, of: Option<&str>, limit: u32, json: bool) -> Result<()> {
    #[derive(Deserialize)]
    struct Its {
        account: String,
    }
    #[derive(Deserialize)]
    struct Me {
        accounts: Vec<One>,
    }
    #[derive(Deserialize)]
    struct One {
        id: String,
    }
    let open = Open::known(server)?;
    let problem = |refused| open.problem(refused);
    let (account, project) = match of {
        Some(of) => of.split_once('/').map_or((of.to_owned(), None), |(account, project)| (account.to_owned(), Some(project))),
        None if open.is_key => {
            let key = open.ask(Method::GET, "/v1/key").await.map_err(problem)?;
            (open.server.read::<Its>(&key).map_err(problem)?.account, None)
        }
        None => {
            let me = open.ask(Method::GET, "/v1/me").await.map_err(problem)?;
            match open.server.read::<Me>(&me).map_err(problem)?.accounts.as_slice() {
                [only] => (only.id.clone(), None),
                several => {
                    let several: Vec<_> = several.iter().map(|account| account.id.as_str()).collect();
                    return Err(Error::Setup(format!("say whose runs, such as `cloud runs acme`: {}", several.join(", "))));
                }
            }
        }
    };
    let is_name = |name: &str| !name.is_empty() && name.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-');
    if !is_name(&account) || !project.is_none_or(is_name) {
        return Err(Error::Setup(format!("{} is no project, such as acme/shop", of.unwrap_or(&account))));
    }
    let project = project.map(|project| format!("&project={project}")).unwrap_or_default();
    let found = open.ask(Method::GET, &format!("/v1/accounts/{account}/runs?limit={limit}{project}")).await.map_err(problem)?;
    let found: Value = open.server.read(&found).map_err(problem)?;
    if json {
        println!("{found}");
        return Ok(());
    }
    let runs = found["runs"].as_array().map(Vec::as_slice).unwrap_or_default();
    if runs.is_empty() {
        println!("  There are no runs yet");
    }
    for run in runs {
        println!("  {}", Line::read(run)?.text());
    }
    Ok(())
}

/// Waits until a run is over, prints what became of it, and answers how it ended.
pub async fn wait(server: Option<&str>, run: &str, json: bool) -> Result<State> {
    let (open, id) = Open::of(server, run)?;
    let mut last = Instant::now();
    let mut told = None;
    loop {
        match open.run(&id).await {
            Ok(run) => {
                last = Instant::now();
                let line = Line::read(&run)?;
                if !matches!(line.state, State::Waiting | State::Running) {
                    if json {
                        println!("{run}");
                    } else {
                        print!("{}", open.text(&id).await?);
                    }
                    return Ok(line.state);
                }
                // What it waits for, each time that changes.
                if told.as_ref() != Some(&(line.state, line.why.clone())) {
                    eprintln!("  {}", line.text());
                    told = Some((line.state, line.why));
                }
            }
            Err(refused) if refused.may_pass() && last.elapsed() < AWAY => {}
            Err(refused) => return Err(open.problem(refused)),
        }
        sleep(PAUSE).await;
    }
}

/// The ids of the tests of a run that is over, or only of those that failed or did not get their turn.
pub async fn tests(server: Option<&str>, run: &str, only_failed: bool) -> Result<HashSet<String>> {
    let (open, id) = Open::of(server, run)?;
    let problem = |refused| open.problem(refused);
    let line = Line::read(&open.run(&id).await.map_err(problem)?)?;
    eprintln!("  {}", line.text());
    if matches!(line.state, State::Waiting | State::Running) {
        return Err(Error::Setup(format!("{id} is not over yet: `everytest cloud wait {id}` waits for it")));
    }
    let events = open.ask(Method::GET, &format!("/v1/runs/{id}/events?from=0")).await.map_err(problem)?;
    let mut story = Story::default();
    events_in(&String::from_utf8_lossy(&events)).for_each(|event| story.hear(event));
    let is_meant = |went: &Went| !only_failed || matches!(went.outcome.verdict, Verdict::Failed | Verdict::NotRun);
    Ok(story.outcomes().into_iter().filter(is_meant).map(|went| went.name.test).collect())
}

/// Stops a run. One that is over stays as it is.
pub async fn stop(server: Option<&str>, run: &str, json: bool) -> Result<()> {
    let (open, id) = Open::of(server, run)?;
    let problem = |refused| open.problem(refused);
    let answer = open.ask(Method::POST, &format!("/v1/runs/{id}/stop")).await.map_err(problem)?;
    open.server.read::<IgnoredAny>(&answer).map_err(problem)?;
    let run = open.run(&id).await.map_err(problem)?;
    if json {
        println!("{run}");
    } else {
        println!("  {}", Line::read(&run)?.text());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_of_a_run_cannot_steer_the_terminal() {
        let run = serde_json::json!({
            "id": "r_1", "number": 7, "project": "shop", "branch": "a\u{1b}[31m\nb", "state": "failed", "tests": 3, "done": 3, "failed": 1
        });
        assert_eq!(Line::read(&run).unwrap().text(), "✗ r_1 #7 shop (a[31mb) failed: 3 of 3 tests ran, 1 failed");
    }
}
