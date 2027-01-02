//! What a team's server knows, asked with the sign-in of `everytest login`.

use std::{
    collections::BTreeMap,
    fs,
    io::{BufRead, BufReader},
    path::Path,
    thread,
    time::Duration,
};

use base64::{Engine as _, prelude::BASE64_STANDARD};
use everytest_protocol::event::{Event, Shown};
use serde::{Deserialize, de::DeserializeOwned};
use ureq::{Agent, Body, http::Response};

use crate::{
    past::{Past, Runs as Keeper},
    runner::News,
};

const PATIENCE: Duration = Duration::from_secs(20);

/// How often in a row a run cannot be read before that is said.
const MOST_FAILURES: usize = 5;

/// A server where somebody is signed in.
#[derive(Clone)]
pub struct Server {
    address: String,
    token: String,
    agent: Agent,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Problem {
    /// The server does not know the sign-in any more.
    SignedOut,
    /// For people to read.
    Said(String),
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Account {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Run {
    pub id: String,
    pub number: u64,
    pub project: String,
    pub branch: Option<String>,
    pub commit: Option<String>,
    pub by: By,
    /// Milliseconds since 1970.
    pub started: u64,
    pub duration: Option<f64>,
    pub state: State,
    pub tests: usize,
    pub done: usize,
    pub failed: usize,
    /// These and the machine are missing at older servers.
    #[serde(default)]
    pub flaky: usize,
    #[serde(default)]
    pub aside: usize,
    pub machine: Option<String>,
    /// What it waits for, or why it was stopped or did not begin.
    pub why: Option<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct By {
    pub name: String,
    pub kind: Kind,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Person,
    Agent,
    Ci,
    #[serde(other)]
    Other,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Waiting,
    Running,
    Passed,
    Failed,
    Stopped,
    Refused,
    #[serde(other)]
    Unknown,
}

impl State {
    pub fn goes_on(self) -> bool {
        matches!(self, Self::Waiting | Self::Running)
    }
}

/// Tests that fail for the same reason.
#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Fix {
    pub project: String,
    pub branch: Option<String>,
    /// The run that says so.
    pub run: String,
    pub titles: Vec<String>,
    pub file: String,
    pub line: u32,
    pub step: Option<usize>,
    /// What the step did.
    pub title: Option<String>,
    pub error: String,
    #[serde(default)]
    pub similar: Vec<String>,
    pub picture: Option<String>,
    pub tests: usize,
    pub since: u64,
}

#[derive(Default, Deserialize)]
pub struct Fixes {
    pub fixes: Vec<Fix>,
    #[serde(default)]
    pub projects: Vec<Project>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Project {
    pub id: String,
}

/// How each test of a project went in its last runs, which come newest first.
#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Tests {
    pub runs: Vec<Run>,
    pub tests: Vec<OverTime>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct OverTime {
    pub test: String,
    /// As its config calls it.
    #[serde(default)]
    pub project: String,
    pub file: String,
    pub line: u32,
    pub titles: Vec<String>,
    /// One for each run, missing where it was not among the tests.
    pub runs: Vec<Option<Outcome>>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Outcome {
    pub verdict: Verdict,
    pub duration: Option<f64>,
    pub error: Option<String>,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "kebab-case")]
pub enum Verdict {
    Passed,
    Flaky,
    Failed,
    Aside,
    Skipped,
    NotRun,
    #[serde(other)]
    Other,
}

impl Verdict {
    pub fn said(self) -> &'static str {
        match self {
            Self::Passed => "passed",
            Self::Flaky => "passed on a second try",
            Self::Failed => "failed",
            Self::Aside => "set aside",
            Self::Skipped => "skipped",
            Self::NotRun | Self::Other => "did not run to its end",
        }
    }
}

#[derive(Deserialize)]
pub struct Runs {
    pub runs: Vec<Run>,
    pub more: bool,
}

/// Which runs to ask for. What is not said is all the same.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Only {
    pub project: Option<String>,
    pub branch: Option<String>,
    pub state: Option<&'static str>,
    pub by: Option<&'static str>,
}

/// Where somebody is signed in, as `everytest login` wrote it.
pub fn signed_in(file: &Path) -> Vec<Server> {
    #[derive(Deserialize)]
    struct Entry {
        token: String,
    }
    let known = fs::read(file).ok().and_then(|text| serde_json::from_slice::<BTreeMap<String, Entry>>(&text).ok());
    // A token does not follow to another address.
    let config = Agent::config_builder()
        .timeout_global(Some(PATIENCE))
        .timeout_connect(Some(PATIENCE))
        .timeout_recv_response(Some(PATIENCE))
        .max_redirects(0)
        .http_status_as_error(false)
        .build();
    let agent = Agent::new_with_config(config);
    let server = |(address, Entry { token })| Server { address, token, agent: agent.clone() };
    known.unwrap_or_default().into_iter().map(server).collect()
}

impl Server {
    pub fn host(&self) -> &str {
        self.address.split_once("://").map_or(&self.address, |(_, host)| host)
    }

    pub fn accounts(&self) -> Result<Vec<Account>, Problem> {
        #[derive(Deserialize)]
        struct Me {
            accounts: Vec<Account>,
        }
        self.ask::<Me>("/v1/me", &[]).map(|me| me.accounts)
    }

    /// The newest come first, those that began before `before` if it is given.
    pub fn runs(&self, account: &str, only: &Only, before: Option<u64>) -> Result<Runs, Problem> {
        let before = before.map(|before| before.to_string());
        let asked = [
            ("project", only.project.as_deref()),
            ("branch", only.branch.as_deref()),
            ("state", only.state),
            ("by", only.by),
            ("before", before.as_deref()),
        ];
        let asked: Vec<_> = asked.into_iter().filter_map(|(name, value)| Some((name, value?))).collect();
        self.ask(&format!("/v1/accounts/{account}/runs"), &asked)
    }

    /// What the newest run of each project and branch says.
    pub fn fixes(&self, account: &str) -> Result<Fixes, Problem> {
        self.ask(&format!("/v1/accounts/{account}/fixes"), &[])
    }

    pub fn tests(&self, account: &str, project: &str, branch: Option<&str>) -> Result<Tests, Problem> {
        let branch = branch.map(|branch| ("branch", branch));
        let asked: Vec<_> = [("project", project)].into_iter().chain(branch).collect();
        self.ask(&format!("/v1/accounts/{account}/tests"), &asked)
    }

    pub fn run(&self, id: &str) -> Result<Run, Problem> {
        self.ask(&format!("/v1/runs/{id}"), &[])
    }

    pub fn picture(&self, id: &str, name: &str) -> Option<Vec<u8>> {
        self.get(&format!("/v1/runs/{id}/pictures/{name}"), &[]).ok()?.body_mut().read_to_vec().ok()
    }

    /// Tells the events of a run after the first `heard`, for as long as the server goes on. Answers whether somebody listens.
    fn follow(&self, id: &str, heard: &mut usize, tell: &mut dyn FnMut(Event) -> bool) -> Result<bool, Problem> {
        let from = heard.to_string();
        let answer = self.get(&format!("/v1/runs/{id}/events"), &[("from", &from)])?;
        let mut lines = BufReader::new(answer.into_body().into_reader());
        let mut line = String::new();
        while lines.read_line(&mut line).is_ok_and(|read| read > 0) && line.ends_with('\n') {
            *heard += 1;
            if serde_json::from_str(&line).is_ok_and(|event| !tell(event)) {
                return Ok(false);
            }
            line.clear();
        }
        Ok(true)
    }

    fn ask<T: DeserializeOwned>(&self, path: &str, asked: &[(&str, &str)]) -> Result<T, Problem> {
        let mut answer = self.get(path, asked)?;
        answer
            .body_mut()
            .read_json()
            .map_err(|_| Problem::Said(format!("{} does not answer like a server of EveryTest", self.address)))
    }

    fn get(&self, path: &str, asked: &[(&str, &str)]) -> Result<Response<Body>, Problem> {
        #[derive(Deserialize)]
        struct Refusal {
            error: String,
        }
        let request = self.agent.get(format!("{}{path}", self.address)).query_pairs(asked.iter().copied());
        // The events of a run that goes on come for as long as it does.
        let request = if path.ends_with("/events") { request.config().timeout_global(None).build() } else { request };
        let answer = request.header("authorization", format!("Bearer {}", self.token)).call();
        let mut answer = answer.map_err(|error| Problem::Said(format!("Cannot reach {}: {error}", self.address)))?;
        match answer.status().as_u16() {
            200..300 => Ok(answer),
            401 => Err(Problem::SignedOut),
            status => {
                let refusal = answer.body_mut().read_json::<Refusal>();
                Err(Problem::Said(
                    refusal.map_or_else(|_| format!("{} answered {status}", self.address), |refusal| refusal.error),
                ))
            }
        }
    }
}

impl Server {
    /// What [`Keeper::tell`] does, with the names of the pictures only.
    pub fn hear(&self, id: &str, tell: &dyn Fn(News) -> bool) {
        let (mut heard, mut finished, mut failures) = (0, None, 0);
        let problem = loop {
            let before = heard;
            let told = self.follow(id, &mut heard, &mut |event| {
                if let Event::Finished { problem, .. } = &event {
                    finished = Some(problem.clone());
                }
                tell(News::Happened(Box::new(event)))
            });
            failures = if heard > before { 0 } else { failures + 1 };
            match told {
                Ok(false) => return,
                Ok(true) if finished.is_some() => break finished.flatten(),
                Ok(true) => match self.run(id) {
                    Ok(run) if !run.state.goes_on() => break run.why,
                    _ => {}
                },
                Err(Problem::SignedOut) => break Some("You are not signed in any more. Run `everytest login`.".into()),
                Err(Problem::Said(said)) if failures >= MOST_FAILURES => break Some(said),
                Err(Problem::Said(_)) => {}
            }
            thread::sleep(Duration::from_secs(1));
        };
        tell(News::Over { is_ok: problem.is_none(), said: problem.unwrap_or_default() });
    }
}

impl Keeper for Server {
    /// Those of a team are asked for page by page, see [`Server::runs`].
    fn list(&self) -> Vec<Past> {
        Vec::new()
    }

    fn tell(&self, id: &str, tell: &dyn Fn(News) -> bool) {
        self.hear(id, &|mut news| {
            if let News::Happened(event) = &mut news
                && let Event::Screen { shows, .. } = &mut **event
                && let Shown::File(name) = shows
            {
                *shows = Shown::Picture(BASE64_STANDARD.encode(self.picture(id, name).unwrap_or_default()));
            }
            tell(news)
        });
    }

    /// The server is not sent any code.
    fn source(&self, _: &str, _: &Path) -> Option<String> {
        None
    }
}

#[cfg(test)]
mod tests {
    use std::{
        env,
        io::{BufRead, BufReader, Write},
        net::TcpListener,
        process,
        thread::{self, JoinHandle},
    };

    use super::*;

    /// Answers once, and tells what it was asked.
    fn answering(status: &str, body: &str) -> (Server, JoinHandle<Vec<String>>) {
        let (server, heard) = answering_each(vec![(status.to_owned(), body.to_owned())]);
        (server, thread::spawn(move || heard.join().unwrap().remove(0)))
    }

    fn answering_each(answers: Vec<(String, String)>) -> (Server, JoinHandle<Vec<Vec<String>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let here = address.clone();
        let heard = thread::spawn(move || {
            let answer = |(status, body): (String, String)| {
                let (mut stream, _) = listener.accept().unwrap();
                let lines = BufReader::new(stream.try_clone().unwrap()).lines().map(Result::unwrap);
                let lines = lines.take_while(|line| !line.is_empty()).collect();
                let head = format!("content-length: {}\r\nlocation: {here}/other\r\nconnection: close", body.len());
                write!(stream, "HTTP/1.1 {status}\r\n{head}\r\n\r\n{body}").unwrap();
                lines
            };
            answers.into_iter().map(answer).collect()
        });
        let file = env::temp_dir().join(format!("everytest-studio-{}-{}.json", process::id(), address.replace([':', '/'], "-")));
        fs::write(&file, serde_json::json!({ &address: { "name": "Rosa", "token": "t_1" } }).to_string()).unwrap();
        let server = signed_in(&file).remove(0);
        fs::remove_file(file).unwrap();
        (server, heard)
    }

    #[test]
    fn asks_for_the_runs_somebody_wants_to_see() {
        // As a server says it that is older than flaky tests, and newer than this Studio.
        let run = r#"{"id":"r_1","number":131,"account":"tinmug","project":"shop","by":{"name":"Ada","kind":"robot"},"started":5,
            "state":"dreaming","tests":44,"done":29,"failed":3,"mood":"good"}"#;
        let (server, heard) = answering("200 OK", &format!(r#"{{"runs":[{run}],"more":true}}"#));
        let only = Only { branch: Some("a b&c".into()), state: Some("failed"), ..Only::default() };
        let Runs { runs, more } = server.runs("tinmug", &only, Some(7)).ok().unwrap();
        assert!(more && runs[0].number == 131 && runs[0].flaky == 0 && runs[0].machine.is_none());
        assert_eq!((runs[0].by.kind, runs[0].state), (Kind::Other, State::Unknown));
        let heard = heard.join().unwrap();
        assert_eq!(heard[0], "GET /v1/accounts/tinmug/runs?branch=a%20b%26c&state=failed&before=7 HTTP/1.1");
        assert!(heard.iter().any(|line| line.eq_ignore_ascii_case("authorization: Bearer t_1")));
    }

    #[test]
    fn says_why_there_is_no_answer() {
        let of = |status: &str, body: &str| answering(status, body).0.accounts().unwrap_err();
        assert_eq!(of("401 Unauthorized", "{}"), Problem::SignedOut);
        assert_eq!(
            of("403 Forbidden", r#"{"error":"you are not in this account"}"#),
            Problem::Said("you are not in this account".into())
        );
        assert!(matches!(of("302 Found", ""), Problem::Said(said) if said.ends_with("answered 302")));
        assert!(
            matches!(of("200 OK", "<html>"), Problem::Said(said) if said.ends_with("does not answer like a server of EveryTest"))
        );
    }

    #[test]
    fn goes_on_where_the_line_broke() {
        let ok = |body: String| ("200 OK".to_owned(), body);
        let line = |event: &str| format!("{event}\n");
        let began = line(r#"{"event":"began","test":"a","attempt":0,"carries_on":false,"at":0,"worker":0}"#);
        let screen = line(r#"{"event":"screen","test":"a","at":1,"shows":{"file":"1.png"}}"#);
        let finished = line(r#"{"event":"finished","passed":true,"duration":2,"problem":null}"#);
        let running = r#"{"id":"r_1","number":1,"project":"shop","by":{"name":"Ada","kind":"person"},"started":5,"state":"running",
            "tests":1,"done":0,"failed":0}"#;
        // The second line breaks off, and comes again.
        let broken = format!("{began}{}", &screen[..20]);
        let (server, heard) = answering_each(vec![ok(broken), ok(running.into()), ok(screen + &finished), ok("picture".into())]);
        let told = std::cell::RefCell::new(Vec::new());
        server.tell("r_1", &|news| {
            told.borrow_mut().push(match news {
                News::Happened(event) => match *event {
                    Event::Screen { shows: Shown::Picture(picture), .. } => picture,
                    event => event.name().to_owned(),
                },
                News::Over { is_ok, .. } => format!("over {is_ok}"),
            });
            true
        });
        assert_eq!(*told.borrow(), ["began", &BASE64_STANDARD.encode("picture"), "finished", "over true"]);
        let asked: Vec<_> = heard.join().unwrap().into_iter().map(|lines: Vec<String>| lines[0].clone()).collect();
        let of = |path: &str| format!("GET /v1/runs/r_1{path} HTTP/1.1");
        assert_eq!(asked, [of("/events?from=0"), of(""), of("/events?from=1"), of("/pictures/1.png")]);
    }
}
