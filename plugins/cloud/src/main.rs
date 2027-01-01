//! Reaches the machine that a server of EveryTest gave a run: by itself, if the server says how, or else through that server.
//!
//! Through the server, what the program there writes comes as the body of one long answer; what it is to read goes up as one
//! request after the other.

mod socket;

use std::{env, fs, io::ErrorKind, path::PathBuf, sync::Mutex as Held, time::Duration};

use everytest_plugin_sdk::{
    Action, Events, Json, Plugin, PluginError, Result,
    connection::{DATA, Data, ENDED, Ended, KIND, SAID, START, Said, Start, Target, WRITE},
    from_json, is_here,
    machines::Reach,
    serve, to_json,
};
use futures_util::StreamExt;
use reqwest::{Client, ClientBuilder, RequestBuilder, Response, StatusCode, Url, redirect::Policy};
use serde::Deserialize;
use serde_json::value::RawValue;
use tokio::{
    sync::{Mutex, mpsc},
    task::JoinHandle,
    time::{sleep, timeout},
};

/// How long the server may take to answer.
const PATIENCE: Duration = Duration::from_secs(30);
/// How long a machine may take to be there and start a program.
const PATIENCE_FOR_START: Duration = Duration::from_secs(120);
/// Something comes every 5 seconds, or the connection is gone.
const SILENCE: Duration = Duration::from_secs(15);
/// How much goes up in one request at most, and how many parts wait for it.
const MOST: usize = 4 << 20;
const PARTS: usize = 64;
/// Between two questions whether a machine is on.
const PAUSE: Duration = Duration::from_millis(500);

struct Cloud;

/// What the command wrote down for its run.
#[derive(Deserialize)]
struct Pass {
    server: String,
    key: String,
}

struct Machine {
    http: Client,
    pass: Pass,
    run: String,
    events: Events,
    input: Mutex<Option<mpsc::Sender<Vec<u8>>>>,
    running: Held<Vec<JoinHandle<()>>>,
}

#[derive(Deserialize)]
struct Refusal {
    error: String,
}

#[derive(Deserialize)]
struct Heard {
    state: String,
    why: Option<String>,
}

#[derive(Deserialize)]
struct OnMachine {
    is_on: bool,
    why: Option<String>,
    reach: Option<Reach>,
}

#[derive(Deserialize)]
struct Shell {
    shell: String,
}

#[derive(Deserialize)]
struct Told<'a> {
    event: &'a str,
    #[serde(borrow)]
    data: &'a RawValue,
}

impl Plugin for Cloud {
    type Session = Machine;

    fn name(&self) -> &str {
        "cloud"
    }

    fn version(&self) -> &str {
        env!("CARGO_PKG_VERSION")
    }

    fn actions(&self) -> Vec<Action> {
        Vec::new()
    }

    fn kinds(&self) -> Vec<String> {
        vec![KIND.to_owned()]
    }

    async fn open(&self, config: Option<&RawValue>, events: Events) -> Result<Machine> {
        let Target { options, .. } = from_json(config)?;
        let run = options.get("host").and_then(|host| host.as_str()).unwrap_or_default().to_owned();
        let pass = pass(&run)?;
        let http = client(&pass.server)
            .user_agent(concat!("everytest/", env!("CARGO_PKG_VERSION")))
            .connect_timeout(PATIENCE)
            .redirect(Policy::none())
            .build()
            .map_err(PluginError::internal)?;
        let machine = Machine { http, pass, run, events, input: Mutex::default(), running: Held::default() };
        let asked = machine.post("events?from=0").timeout(PATIENCE);
        let answer = answered(asked).await?.bytes().await.map_err(lost)?;
        let Heard { state, why } = serde_json::from_slice(&answer).map_err(PluginError::internal)?;
        // What the tests of a run that is over left there can still be fetched.
        if !matches!(&*state, "running" | "passed" | "failed") {
            return Err(PluginError::invalid(
                why.unwrap_or_else(|| format!("this run is {state}, so it has no machine any more")),
            ));
        }
        Ok(machine)
    }

    async fn call(&self, machine: &Machine, action: &str, params: Option<&RawValue>) -> Result<Json> {
        match action {
            START => machine.start(from_json(params)?).await?,
            WRITE => {
                let input = machine.input.lock().await;
                let input = input.as_ref().ok_or_else(|| PluginError::invalid("nothing was started"))?;
                let taken = input.send(from_json::<Data>(params)?.data).await;
                taken.map_err(|_| PluginError::closed("the connection to the machine is gone"))?;
            }
            _ => return Err(PluginError::unsupported(action)),
        }
        to_json(&())
    }

    async fn close(&self, machine: &Machine) -> Result<()> {
        machine.running.lock().unwrap().drain(..).for_each(|task| task.abort());
        Ok(())
    }
}

/// What asks `address`. On this computer it does not go through a proxy.
fn client(address: &str) -> ClientBuilder {
    let is_here = Url::parse(address).is_ok_and(|url| url.host_str().is_some_and(is_here));
    if is_here { Client::builder().no_proxy() } else { Client::builder() }
}

/// How to get to the machine of `run`.
fn pass(run: &str) -> Result<Pass> {
    if run.is_empty() || !run.chars().all(|letter| letter.is_ascii_alphanumeric() || matches!(letter, '_' | '-')) {
        return Err(PluginError::invalid("cloud needs a run, such as cloud://r_…; `everytest check --on everytest` begins one"));
    }
    let settings = env::var_os("XDG_CONFIG_HOME").filter(|path| !path.is_empty()).map(PathBuf::from);
    let settings = settings.or_else(|| Some(env::home_dir()?.join(".config")));
    let settings = settings.ok_or_else(|| PluginError::invalid("there is no home directory"))?;
    let text = fs::read(settings.join("everytest/cloud").join(format!("{run}.json"))).map_err(|error| match error.kind() {
        ErrorKind::NotFound => PluginError::invalid("this run is over, or another computer began it"),
        _ => PluginError::internal(error),
    })?;
    serde_json::from_slice(&text).map_err(PluginError::internal)
}

fn lost(error: reqwest::Error) -> PluginError {
    PluginError::closed(format!("the connection to the server is gone: {}", error.without_url()))
}

/// The answer to `request`. An error is `invalid` if it is of no use to ask again.
async fn answered(request: RequestBuilder) -> Result<Response> {
    accepted(request.send().await.map_err(lost)?).await
}

async fn accepted(answer: Response) -> Result<Response> {
    let status = answer.status();
    if status.is_success() {
        return Ok(answer);
    }
    let body = answer.bytes().await.unwrap_or_default();
    let why =
        serde_json::from_slice(&body).map_or_else(|_| format!("the server answered {status}"), |refusal: Refusal| refusal.error);
    Err(if status.is_client_error() { PluginError::invalid(why) } else { PluginError::closed(why) })
}

impl Machine {
    fn post(&self, path: &str) -> RequestBuilder {
        self.http.post(format!("{}/v1/runs/{}/{path}", self.pass.server, self.run)).bearer_auth(&self.pass.key)
    }

    /// How to get to the machine without the server, once it is on. Until then it says what it waits for.
    async fn reach(&self) -> Result<Option<Reach>> {
        let mut told = None;
        loop {
            let answer = self.post("reach").timeout(PATIENCE).send().await.map_err(lost)?;
            // An older server does not know the question. If it is the run that it does not know, it says so next.
            if answer.status() == StatusCode::NOT_FOUND {
                return Ok(None);
            }
            let answer = accepted(answer).await?.bytes().await.map_err(lost)?;
            let OnMachine { is_on, why, reach } = serde_json::from_slice(&answer).map_err(PluginError::internal)?;
            if is_on {
                return Ok(reach);
            }
            if why.is_some() && why != told {
                told.clone_from(&why);
                self.events.emit(SAID, to_json(&Said { text: why.unwrap_or_default() })?);
            }
            sleep(PAUSE).await;
        }
    }

    async fn start(&self, start: Start) -> Result<()> {
        let late = |_| PluginError::closed("the machine does not start a program");
        let (input, parts) = mpsc::channel(PARTS);
        let events = self.events.clone();
        let running = if let Some(reach) = timeout(PATIENCE_FOR_START, self.reach()).await.map_err(late)?? {
            let (up, down) = socket::open(reach, &start).await?.split();
            [tokio::spawn(socket::pass_down(down, events)), tokio::spawn(socket::pass_up(up, parts))]
        } else {
            let (answer, lines, shell) = timeout(PATIENCE_FOR_START, self.shell(start)).await.map_err(late)??;
            let up = self.post(&format!("shells/{shell}")).timeout(PATIENCE * 2);
            [tokio::spawn(pass_down(answer, lines, events.clone())), tokio::spawn(pass_up(up, parts, events))]
        };
        *self.input.lock().await = Some(input);
        self.running.lock().unwrap().extend(running);
        Ok(())
    }

    /// Starts it through the server.
    async fn shell(&self, start: Start) -> Result<(Response, Lines, String)> {
        let body = serde_json::to_vec(&start).map_err(PluginError::internal)?;
        let mut answer = answered(self.post("shells").header("content-type", "application/json").body(body)).await?;
        let mut lines = Lines::default();
        let line = lines.next(&mut answer).await?;
        let Shell { shell } = serde_json::from_slice(&line).map_err(PluginError::internal)?;
        Ok((answer, lines, shell))
    }
}

/// Lines of a body that comes bit by bit.
#[derive(Default)]
struct Lines {
    rest: Vec<u8>,
    /// How much of it was searched.
    seen: usize,
}

impl Lines {
    /// The next one that is not empty.
    async fn next(&mut self, answer: &mut Response) -> Result<Vec<u8>> {
        loop {
            if let Some(end) = self.rest[self.seen..].iter().position(|byte| *byte == b'\n') {
                let line: Vec<u8> = self.rest.drain(..=self.seen + end).collect();
                self.seen = 0;
                if line.len() > 1 {
                    return Ok(line);
                }
                continue;
            }
            self.seen = self.rest.len();
            let more = timeout(SILENCE, answer.chunk()).await;
            let more = more.map_err(|_| PluginError::closed("nothing comes from the server any more"))?.map_err(lost)?;
            self.rest.extend_from_slice(&more.ok_or_else(|| PluginError::closed("the server ended the connection"))?);
        }
    }
}

async fn pass_down(mut answer: Response, mut lines: Lines, events: Events) {
    loop {
        let line = match lines.next(&mut answer).await {
            Ok(line) => line,
            Err(error) => return tell_lost(&events, error.message),
        };
        let Ok(Told { event, data }) = serde_json::from_slice(&line) else { continue };
        if matches!(event, DATA | SAID | ENDED) {
            events.emit(event, data.to_owned());
        }
        if event == ENDED {
            return;
        }
    }
}

/// Sends what is there, and then what came in the meantime.
async fn pass_up(request: RequestBuilder, mut parts: mpsc::Receiver<Vec<u8>>, events: Events) {
    while let Some(mut bytes) = parts.recv().await {
        while bytes.len() < MOST
            && let Ok(more) = parts.try_recv()
        {
            bytes.extend(more);
        }
        // The last part that was added can be more than still had room.
        for bytes in bytes.chunks(MOST) {
            let Some(request) = request.try_clone() else { return };
            if let Err(error) = answered(request.body(bytes.to_vec())).await {
                return tell_lost(&events, error.message);
            }
        }
    }
}

fn tell_lost(events: &Events, why: String) {
    if let Ok(ended) = to_json(&Ended { code: None, lost: Some(why) }) {
        events.emit(ENDED, ended);
    }
}

#[tokio::main]
async fn main() -> std::io::Result<()> {
    serve(Cloud).await
}
