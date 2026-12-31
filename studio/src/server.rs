//! What a team's server knows, asked with the sign-in of `everytest login`.

use std::{collections::BTreeMap, fs, path::Path, time::Duration};

use serde::{Deserialize, de::DeserializeOwned};
use ureq::{Agent, Body, http::Response};

const PATIENCE: Duration = Duration::from_secs(20);

/// A server, and who is signed in there.
#[derive(Clone)]
pub struct Server {
    pub address: String,
    pub name: String,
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
        name: String,
        token: String,
    }
    let known = fs::read(file).ok().and_then(|text| serde_json::from_slice::<BTreeMap<String, Entry>>(&text).ok());
    // A token does not follow to another address.
    let config = Agent::config_builder().timeout_global(Some(PATIENCE)).max_redirects(0).http_status_as_error(false).build();
    let agent = Agent::new_with_config(config);
    let server = |(address, Entry { name, token })| Server { address, name, token, agent: agent.clone() };
    known.unwrap_or_default().into_iter().map(server).collect()
}

impl Server {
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
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let answer = format!(
            "HTTP/1.1 {status}\r\ncontent-length: {}\r\nlocation: {address}/other\r\nconnection: close\r\n\r\n{body}",
            body.len()
        );
        let heard = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let lines = BufReader::new(stream.try_clone().unwrap()).lines().map(Result::unwrap);
            let lines = lines.take_while(|line| !line.is_empty()).collect();
            stream.write_all(answer.as_bytes()).unwrap();
            lines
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
}
