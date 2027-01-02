//! Sends a run to a server while it goes on.
//!
//! It reads what the run leaves on disk, so what goes to the server is hidden there as it is here. Nothing that goes wrong with
//! it changes how the tests end.

use std::{
    collections::HashSet,
    env,
    fs::File,
    future::pending,
    io::{ErrorKind, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use everytest_engine::{
    Output,
    session::{self, Reply},
};
use everytest_protocol::{
    event::{EVENTS, Event, PICTURES, Run, Shown},
    machines::Wants,
};
use everytest_remote::{Telling, Tells};
use reqwest::{Method, RequestBuilder, StatusCode};
use serde::{Deserialize, de::DeserializeOwned};
use tokio::{
    fs,
    sync::{mpsc, watch},
    task::JoinHandle,
    time::sleep,
};
use url::Url;

use crate::{
    api::{Begun, Heard, JOBS, JobKey, LARGEST, NewJob, NewRun, Refusal, State},
    checkup::reason,
    client::{Server, chosen, file, read},
};

/// How often it looks for more.
const PAUSE: Duration = Duration::from_millis(300);
/// How often the server hears that a run goes on in which nothing happens.
const SIGN_OF_LIFE: Duration = Duration::from_secs(15);
/// How long the command waits for the rest after its tests.
const PATIENCE: Duration = Duration::from_secs(60);
/// How much is sent at once, if there is that much.
const BATCH: usize = 1 << 20;

/// Why something did not arrive.
pub enum Failed {
    /// It never will.
    Refused(String),
    /// It may if it is tried again.
    Unreachable(String),
}

/// How a command shows that it may send a run.
pub enum Proof {
    Key(String),
    /// The CI service says which repository this is. The project is one such as `acme/shop`.
    Job {
        project: String,
    },
}

impl Proof {
    /// What the environment has, if it asks for a run to be sent.
    pub fn from_env() -> Option<Self> {
        let project = || variable("EVERYTEST_PROJECT").map(|project| Self::Job { project });
        variable("EVERYTEST_KEY").map(Self::Key).or_else(project)
    }
}

/// Where a key comes from.
const KEYS: &str = "the page `Projects and keys` of the server makes one";

/// Says so if a server is named for a run that has nothing to get in with.
pub fn tell_if_kept_back() {
    if let (Some(server), None) = (variable("EVERYTEST_SERVER"), Proof::from_env()) {
        let asks = ["EVERYTEST_ID_TOKEN", "ACTIONS_ID_TOKEN_REQUEST_URL"].into_iter().any(|name| variable(name).is_some());
        let (name, how) =
            if asks { ("EVERYTEST_PROJECT", "the project that gets it, such as acme/shop") } else { ("EVERYTEST_KEY", KEYS) };
        eprintln!("  ! this run is not sent to {server}, as {name} is not set: {how}");
    }
}

fn variable(name: &str) -> Option<String> {
    env::var(name).ok().filter(|value| !value.is_empty())
}

/// The server that `EVERYTEST_SERVER` names, or the only one that this user knows.
pub fn server() -> Result<Server, everytest_engine::Error> {
    Server::at(&chosen(variable("EVERYTEST_SERVER").as_deref(), &read(&file()?)?)?)
}

/// Sends the run of this command.
pub struct Sender {
    folder: mpsc::UnboundedSender<PathBuf>,
    over: watch::Sender<bool>,
    stopped: watch::Receiver<bool>,
    sending: JoinHandle<Result<Option<String>, String>>,
}

impl Sender {
    /// Sends to the server that `EVERYTEST_SERVER` names, or to the only one that this user knows.
    pub fn new(proof: Proof) -> Self {
        let (folder, mut folders) = mpsc::unbounded_channel();
        let (over, mut is_over) = watch::channel(false);
        let (stop, stopped) = watch::channel(false);
        let sending = tokio::spawn(async move {
            let folder = tokio::select! {
                biased;
                Some(folder) = folders.recv() => folder,
                _ = is_over.wait_for(|is_over| *is_over) => return Ok(None),
            };
            let server = server().map_err(|error| error.to_string())?;
            let mut sending = Sending::new(server, proof, folder);
            let sent = send(&mut sending, is_over).await;
            stop.send_replace(sending.is_stopped);
            sent
        });
        Self { folder, over, stopped, sending }
    }

    /// Takes the folder that the run is kept in.
    pub fn folder(&self) -> impl Fn(PathBuf) + Clone + Send + 'static {
        let folder = self.folder.clone();
        move |found| {
            let _ = folder.send(found);
        }
    }

    /// Waits until somebody stops the run on the server.
    pub fn stopped(&self) -> impl Future<Output = ()> + Send + 'static {
        let mut stopped = self.stopped.clone();
        async move {
            if stopped.wait_for(|is_stopped| *is_stopped).await.is_err() {
                pending().await
            }
        }
    }

    /// Waits until all is sent, and says where the run is now.
    pub async fn finish(self) {
        self.over.send_replace(true);
        match self.sending.await {
            Ok(sent) => say(sent),
            Err(error) => say(Err(error.to_string())),
        }
    }
}

/// Says where a run is now, or why it is not.
pub fn say(sent: Result<Option<String>, String>) {
    match sent {
        Ok(Some(page)) => eprintln!("  This run: {page}"),
        Ok(None) => {}
        Err(reason) => eprintln!("  ! the server does not have all of this run: {reason}"),
    }
}

/// Tells a server about a run for another computer, from the machine that it is on. It ends with the run.
pub async fn tell() -> everytest_engine::Result<()> {
    let odd = |problem: String| everytest_engine::Error::Setup(format!("this is for EveryTest itself: {problem}"));
    let mut text = String::new();
    std::io::stdin().read_to_string(&mut text).map_err(|error| odd(error.to_string()))?;
    let Telling { tells: Tells { server, run, key }, log } =
        serde_json::from_str(&text).map_err(|error| odd(error.to_string()))?;
    let mut sending = Sending::new(Server::at(&server)?, Proof::Key(key), PathBuf::new());
    sending.follow(run.clone());
    let _beat = Beat::new(&sending, &run);
    sending.folder = loop {
        // Asked first: what is there afterwards is all.
        let goes_on = session::is_going_on(&log);
        match kept(&log) {
            Some(folder) => break folder,
            None if goes_on => sleep(PAUSE).await,
            None => return Ok(()),
        }
    };
    let (over, is_over) = watch::channel(false);
    let watching = tokio::spawn(async move {
        while session::is_going_on(&log) {
            sleep(PAUSE).await;
        }
        over.send_replace(true);
        over.closed().await;
    });
    let sent = send(&mut sending, is_over).await;
    watching.abort();
    sent.map(drop).map_err(everytest_engine::Error::Setup)
}

/// The folder that the run with this log is kept in, once it said so.
fn kept(log: &Path) -> Option<PathBuf> {
    let text = std::fs::read_to_string(log).ok()?;
    text.lines().find_map(|line| match serde_json::from_str(line) {
        Ok(Reply::Output(Output::Kept(folder))) => Some(folder),
        _ => None,
    })
}

/// Lets the server hear that a run goes on, also when nothing happens in it. Ends with this.
pub struct Beat(JoinHandle<()>);

impl Beat {
    pub fn new(sending: &Sending, id: &str) -> Self {
        let request = sending.server.request(Method::POST, &format!("/v1/runs/{id}/events?from=0"));
        let request = request.bearer_auth(sending.key.as_deref().unwrap_or_default());
        Self(tokio::spawn(async move {
            while let Some(request) = request.try_clone() {
                let _ = request.send().await;
                sleep(SIGN_OF_LIFE).await;
            }
        }))
    }
}

impl Drop for Beat {
    fn drop(&mut self) {
        self.0.abort();
    }
}

pub async fn send(sending: &mut Sending, mut over: watch::Receiver<bool>) -> Result<Option<String>, String> {
    let (mut late, mut is_told) = (None, false);
    loop {
        // Asked first: what is there afterwards is all.
        let is_over = *over.borrow_and_update();
        if is_over && late.is_none() {
            late = Some(Instant::now() + PATIENCE);
        }
        match sending.go_on(is_over).await {
            Ok(()) if is_over || sending.is_stopped => {
                for file in &sending.large {
                    eprintln!("  ! a picture is over {} MB, so the server does not have it: {}", LARGEST >> 20, file.display());
                }
                return Ok(sending.page.clone());
            }
            Err(Failed::Refused(reason)) => return Err(reason),
            Err(Failed::Unreachable(reason)) if late.is_some_and(|late| Instant::now() > late) => return Err(reason),
            Err(Failed::Unreachable(reason)) if is_over && !is_told => {
                eprintln!("  The server does not take this run yet: {reason}. Trying on for up to {} s", PATIENCE.as_secs());
                is_told = true;
            }
            Ok(()) | Err(Failed::Unreachable(_)) => {}
        }
        tokio::select! {
            () = sleep(PAUSE) => {}
            _ = over.changed(), if !is_over => {}
        }
    }
}

pub struct Sending {
    pub server: Server,
    proof: Proof,
    /// What it is asked with, once that is known.
    pub key: Option<String>,
    pub folder: PathBuf,
    /// The id of the run there, once it has begun.
    id: Option<String>,
    pub page: Option<String>,
    /// Somebody stopped it there.
    is_stopped: bool,
    /// How much of the file was read.
    read: u64,
    /// Lines that the server does not have.
    waiting: Vec<String>,
    /// How many it has.
    sent: usize,
    pictures: HashSet<String>,
    /// Those that are too large to be sent.
    large: Vec<PathBuf>,
    said: Instant,
}

impl Sending {
    pub fn new(server: Server, proof: Proof, folder: PathBuf) -> Self {
        Self {
            server,
            proof,
            key: None,
            folder,
            id: None,
            page: None,
            is_stopped: false,
            read: 0,
            waiting: Vec::new(),
            sent: 0,
            pictures: HashSet::new(),
            large: Vec::new(),
            said: Instant::now(),
        }
    }

    /// Goes on with the run that has this id there.
    fn follow(&mut self, id: String) {
        if let Proof::Key(key) = &self.proof {
            self.key = Some(key.clone());
        }
        self.id = Some(id);
    }

    /// Sends what is new.
    async fn go_on(&mut self, is_over: bool) -> Result<(), Failed> {
        match self.look() {
            Ok(()) => {}
            // Nothing ran, so nothing is kept.
            Err(error) if is_over && error.kind() == ErrorKind::NotFound => return Ok(()),
            Err(error) if is_over => return Err(Failed::Refused(error.to_string())),
            // On Windows nobody can read it before the run is over.
            Err(_) => return Ok(()),
        }
        let id = match &self.id {
            Some(id) => id.clone(),
            // A run of no tests is removed again.
            None if !is_over && !self.waiting.iter().any(|line| line.starts_with(r#"{"event":"began""#)) => return Ok(()),
            None => self.begin().await?,
        };
        while !self.waiting.is_empty() && !self.is_stopped {
            let mut size = 0;
            let fits = |line: &&String| {
                size += line.len();
                size <= BATCH
            };
            let count = self.waiting.iter().take_while(fits).count().max(1);
            for name in self.waiting[..count].iter().filter_map(|line| picture(line)).collect::<Vec<_>>() {
                self.send_picture(&id, name).await?;
            }
            let before = self.sent;
            let text = self.waiting[..count].concat();
            self.tell(&id, text).await?;
            if self.sent == before && !self.is_stopped {
                return Err(Failed::Refused("it does not take more of it".into()));
            }
        }
        if self.said.elapsed() > SIGN_OF_LIFE {
            self.tell(&id, String::new()).await?;
        }
        Ok(())
    }

    /// Reads the lines that are new in the file and complete.
    fn look(&mut self) -> std::io::Result<()> {
        let mut file = File::open(self.folder.join(EVENTS))?;
        file.seek(SeekFrom::Start(self.read))?;
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)?;
        let complete = bytes.iter().rposition(|byte| *byte == b'\n').map_or(0, |at| at + 1);
        self.read += complete as u64;
        let is_first = self.read == complete as u64;
        for (at, line) in String::from_utf8_lossy(&bytes[..complete]).split_inclusive('\n').enumerate() {
            self.waiting.push(if is_first && at == 0 { anonymous(line) } else { line.to_owned() });
        }
        Ok(())
    }

    async fn begin(&mut self) -> Result<String, Failed> {
        let first = self.waiting.first().and_then(|line| serde_json::from_str(line).ok());
        let Some(Event::Run(run)) = first else { return Err(Failed::Refused("nobody knows what ran".into())) };
        self.enlist(run, 0).await
    }

    /// Tells the server of a run.
    pub async fn enlist(&mut self, run: Run, machines: u32) -> Result<String, Failed> {
        self.key = Some(match &self.proof {
            Proof::Key(key) => key.clone(),
            Proof::Job { project } => self.job(project).await?,
        });
        let run = NewRun {
            id: run.id,
            branch: run.branch,
            commit: run.commit,
            message: run.message,
            person: run.person,
            agent: run.agent,
            ci: run.ci,
            machines,
            wants: Wants::default(),
        };
        let run = serde_json::to_vec(&run).map_err(|error| Failed::Refused(error.to_string()))?;
        let request = self.server.request(Method::POST, "/v1/runs").header("content-type", "application/json").body(run);
        let Begun { id, lines, page } = self.ask(request).await?;
        self.has(lines)?;
        self.page = Some(page);
        self.id = Some(id.clone());
        Ok(id)
    }

    /// Shows the token of this CI job, and gets a key for it.
    async fn job(&self, project: &str) -> Result<String, Failed> {
        let token = self.token().await?;
        let job = serde_json::to_vec(&NewJob { token, project: project.to_owned() });
        let job = job.map_err(|error| Failed::Refused(error.to_string()))?;
        let request = self.server.request(Method::POST, JOBS).header("content-type", "application/json").body(job);
        Ok(self.ask::<JobKey>(request).await?.key)
    }

    /// GitHub gives a token to who asks for it, others put it into a variable.
    async fn token(&self) -> Result<String, Failed> {
        #[derive(Deserialize)]
        struct Given {
            value: String,
        }
        if let Some(token) = variable("EVERYTEST_ID_TOKEN") {
            return Ok(token);
        }
        let (Some(url), Some(secret)) = (variable("ACTIONS_ID_TOKEN_REQUEST_URL"), variable("ACTIONS_ID_TOKEN_REQUEST_TOKEN"))
        else {
            let how = if variable("GITLAB_CI").is_some() {
                "GitLab does it for jobs that have EVERYTEST_ID_TOKEN below `id_tokens`"
            } else {
                "GitHub does it for jobs with `permissions: id-token: write`, and not for pull requests from forks"
            };
            return Err(Failed::Refused(format!(
                "nothing proves which repository this is. {how}. Elsewhere, set EVERYTEST_KEY: {KEYS}"
            )));
        };
        let odd = |_| Failed::Refused("ACTIONS_ID_TOKEN_REQUEST_URL is no address".into());
        let mut url = Url::parse(&url).map_err(odd)?;
        url.query_pairs_mut().append_pair("audience", &self.server.address);
        let failed = |error: reqwest::Error| Failed::Unreachable(format!("GitHub gives no token: {}", error.without_url()));
        let answer = self.server.http.get(url).bearer_auth(secret).send().await;
        let body = answer.and_then(reqwest::Response::error_for_status).map_err(failed)?.bytes().await.map_err(failed)?;
        let given: Given = serde_json::from_slice(&body).map_err(|_| Failed::Refused("GitHub gives no token".into()))?;
        Ok(given.value)
    }

    async fn tell(&mut self, id: &str, text: String) -> Result<(), Failed> {
        let path = format!("/v1/runs/{id}/events?from={}", self.sent);
        let Heard { lines, state, why } = self.ask(self.server.request(Method::POST, &path).body(text)).await?;
        self.said = Instant::now();
        // One of which nothing was heard for a while is called stopped too, without a reason, and goes on now.
        self.is_stopped = state == State::Stopped && why.is_some();
        self.has(lines)
    }

    /// The server has this many lines by now.
    fn has(&mut self, lines: usize) -> Result<(), Failed> {
        let more = lines.checked_sub(self.sent).filter(|more| *more <= self.waiting.len());
        let more = more.ok_or_else(|| Failed::Refused("it has something else under the name of this run".into()))?;
        self.waiting.drain(..more);
        self.sent = lines;
        Ok(())
    }

    async fn send_picture(&mut self, id: &str, name: String) -> Result<(), Failed> {
        if self.pictures.contains(&name) {
            return Ok(());
        }
        let file = self.folder.join(PICTURES).join(&name);
        // Those of tests that passed may be gone already to make room.
        match fs::read(&file).await {
            Ok(bytes) if bytes.len() > LARGEST => self.large.push(file),
            Ok(bytes) => {
                let path = format!("/v1/runs/{id}/pictures/{name}");
                self.ask::<()>(self.server.request(Method::PUT, &path).body(bytes)).await?;
            }
            Err(_) => {}
        }
        self.pictures.insert(name);
        Ok(())
    }

    pub async fn ask<T: DeserializeOwned>(&self, request: RequestBuilder) -> Result<T, Failed> {
        let address = &self.server.address;
        let unreachable = |error: reqwest::Error| {
            let reason = format!("cannot reach {address}: {}", reason(&error.without_url()));
            // A certificate that is not good is not better a moment later.
            if reason.contains("certificate") { Failed::Refused(reason) } else { Failed::Unreachable(reason) }
        };
        let request = match &self.key {
            Some(key) => request.bearer_auth(key),
            None => request,
        };
        let answer = request.send().await.map_err(unreachable)?;
        let status = answer.status();
        let hint = self.server.versions.hear(address, &answer);
        let body = answer.bytes().await.map_err(unreachable)?;
        if status.is_success() {
            return serde_json::from_slice(&body).map_err(|error| {
                let odd = format!("{address} does not answer like a server of EveryTest: {error}");
                // AWS Lambda says so, with a 200, when the server ended in the middle. The next one may answer.
                let has_crashed = body.starts_with(br#"{"errorType""#);
                if has_crashed { Failed::Unreachable(odd) } else { Failed::Refused(odd) }
            });
        }
        let refusal =
            serde_json::from_slice(&body).map_or_else(|_| format!("it answered {status}"), |refusal: Refusal| refusal.error);
        let refusal = format!("{address}: {refusal}{hint}");
        // 429: AWS Lambda has no place for the server at this moment.
        let is_refused = status.is_client_error() && status != StatusCode::TOO_MANY_REQUESTS;
        Err(if is_refused { Failed::Refused(refusal) } else { Failed::Unreachable(refusal) })
    }
}

/// The first line without where the project is on this computer, and what the computer is called.
fn anonymous(line: &str) -> String {
    match serde_json::from_str(line) {
        Ok(Event::Run(mut run)) => {
            run.root = PathBuf::new();
            run.machine = None;
            serde_json::to_string(&Event::Run(run)).unwrap_or_default() + "\n"
        }
        _ => line.to_owned(),
    }
}

/// The picture that an event names.
fn picture(line: &str) -> Option<String> {
    if !line.starts_with(r#"{"event":"screen""#) {
        return None;
    }
    match serde_json::from_str(line) {
        Ok(Event::Screen { shows: Shown::File(name), .. }) => Some(name),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn where_the_project_is_stays_here() {
        let line = r#"{"event":"run","version":1,"id":"a1","started":5,"root":"/home/ada/shop","machine":"adas-laptop","branch":"main"}"#;
        let said = anonymous(line);
        assert!(!said.contains("ada") && said.contains(r#""branch":"main""#) && said.ends_with("}\n"), "{said}");
    }

    #[test]
    fn finds_the_pictures_that_events_name() {
        assert_eq!(picture(r#"{"event":"screen","test":"a","at":1.0,"shows":{"file":"3.png"}}"#).as_deref(), Some("3.png"));
        assert_eq!(picture(r#"{"event":"screen","test":"a","at":1.0,"shows":{"text":"3.png"}}"#), None);
    }
}
