//! Sends a run to a server while it goes on.
//!
//! It reads what the run leaves on disk, so what goes to the server is hidden there as it is here. Nothing that goes wrong with
//! it changes how the tests end.

use std::{
    collections::HashSet,
    fs::File,
    io::{ErrorKind, Read, Seek, SeekFrom},
    path::PathBuf,
    time::{Duration, Instant},
};

use everytest_protocol::event::{EVENTS, Event, PICTURES, Shown};
use reqwest::{Method, RequestBuilder};
use serde::de::DeserializeOwned;
use tokio::{
    fs,
    sync::{mpsc, watch},
    task::JoinHandle,
    time::sleep,
};

use crate::{
    api::{Begun, Heard, NewRun, Refusal},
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
enum Failed {
    /// It never will.
    Refused(String),
    /// It may if it is tried again.
    Unreachable(String),
}

/// Sends the run of this command.
pub struct Sender {
    folder: mpsc::UnboundedSender<PathBuf>,
    over: watch::Sender<bool>,
    sending: JoinHandle<Result<Option<String>, String>>,
}

impl Sender {
    /// Sends with `key` to `server`, or to the only one that this user knows.
    pub fn new(server: Option<String>, key: String) -> Self {
        let (folder, mut folders) = mpsc::unbounded_channel();
        let (over, mut is_over) = watch::channel(false);
        let sending = tokio::spawn(async move {
            let folder = tokio::select! {
                biased;
                Some(folder) = folders.recv() => folder,
                _ = is_over.wait_for(|is_over| *is_over) => return Ok(None),
            };
            let address = file().and_then(|file| chosen(server.as_deref(), &read(&file)?));
            let server = address.and_then(|address| Server::at(&address)).map_err(|error| error.to_string())?;
            send(Sending::new(server, key, folder), is_over).await
        });
        Self { folder, over, sending }
    }

    /// Takes the folder that the run is kept in.
    pub fn folder(&self) -> impl Fn(PathBuf) + Send + 'static {
        let folder = self.folder.clone();
        move |found| {
            let _ = folder.send(found);
        }
    }

    /// Waits until all is sent, and says where the run is now.
    pub async fn finish(self) {
        self.over.send_replace(true);
        match self.sending.await {
            Ok(Ok(Some(page))) => eprintln!("  This run: {page}"),
            Ok(Ok(None)) => {}
            Ok(Err(reason)) => eprintln!("  ! the server does not have all of this run: {reason}"),
            Err(error) => eprintln!("  ! the server does not have all of this run: {error}"),
        }
    }
}

async fn send(mut sending: Sending, mut over: watch::Receiver<bool>) -> Result<Option<String>, String> {
    let mut late = None;
    loop {
        // Asked first: what is there afterwards is all.
        let is_over = *over.borrow_and_update();
        if is_over && late.is_none() {
            late = Some(Instant::now() + PATIENCE);
        }
        match sending.go_on(is_over).await {
            Ok(()) if is_over => return Ok(sending.page),
            Err(Failed::Refused(reason)) => return Err(reason),
            Err(Failed::Unreachable(reason)) if late.is_some_and(|late| Instant::now() > late) => return Err(reason),
            Ok(()) | Err(Failed::Unreachable(_)) => {}
        }
        tokio::select! {
            () = sleep(PAUSE) => {}
            _ = over.changed(), if !is_over => {}
        }
    }
}

struct Sending {
    server: Server,
    key: String,
    folder: PathBuf,
    /// The id of the run there, once it has begun.
    id: Option<String>,
    page: Option<String>,
    /// How much of the file was read.
    read: u64,
    /// Lines that the server does not have.
    waiting: Vec<String>,
    /// How many it has.
    sent: usize,
    pictures: HashSet<String>,
    said: Instant,
}

impl Sending {
    fn new(server: Server, key: String, folder: PathBuf) -> Self {
        Self {
            server,
            key,
            folder,
            id: None,
            page: None,
            read: 0,
            waiting: Vec::new(),
            sent: 0,
            pictures: HashSet::new(),
            said: Instant::now(),
        }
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
        while !self.waiting.is_empty() {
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
            if self.sent == before {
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
        let run = NewRun { id: run.id, branch: run.branch, commit: run.commit, person: run.person, agent: run.agent, ci: run.ci };
        let run = serde_json::to_vec(&run).map_err(|error| Failed::Refused(error.to_string()))?;
        let request = self.server.request(Method::POST, "/v1/runs").header("content-type", "application/json").body(run);
        let Begun { id, lines, page } = self.ask(request).await?;
        self.has(lines)?;
        self.page = Some(page);
        self.id = Some(id.clone());
        Ok(id)
    }

    async fn tell(&mut self, id: &str, text: String) -> Result<(), Failed> {
        let path = format!("/v1/runs/{id}/events?from={}", self.sent);
        let Heard { lines } = self.ask(self.server.request(Method::POST, &path).body(text)).await?;
        self.said = Instant::now();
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
        // Those of tests that passed may be gone already to make room.
        if let Ok(bytes) = fs::read(self.folder.join(PICTURES).join(&name)).await {
            let path = format!("/v1/runs/{id}/pictures/{name}");
            self.ask::<()>(self.server.request(Method::PUT, &path).body(bytes)).await?;
        }
        self.pictures.insert(name);
        Ok(())
    }

    async fn ask<T: DeserializeOwned>(&self, request: RequestBuilder) -> Result<T, Failed> {
        let address = &self.server.address;
        let unreachable = |error: reqwest::Error| Failed::Unreachable(format!("cannot reach {address}: {}", error.without_url()));
        let answer = request.bearer_auth(&self.key).send().await.map_err(unreachable)?;
        let status = answer.status();
        let body = answer.bytes().await.map_err(unreachable)?;
        if status.is_success() {
            let odd = |error| Failed::Refused(format!("{address} does not answer like a server of EveryTest: {error}"));
            return serde_json::from_slice(&body).map_err(odd);
        }
        let refusal =
            serde_json::from_slice(&body).map_or_else(|_| format!("it answered {status}"), |refusal: Refusal| refusal.error);
        let refusal = format!("{address}: {refusal}");
        Err(if status.is_client_error() { Failed::Refused(refusal) } else { Failed::Unreachable(refusal) })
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
