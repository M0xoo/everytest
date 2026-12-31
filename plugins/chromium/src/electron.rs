//! Electron apps: programs that bring a Chromium of their own, and a process of Node that a test can run scripts in.

use std::{
    collections::VecDeque,
    env, fs, io,
    path::PathBuf,
    process::Stdio,
    sync::{Arc, Mutex},
    time::Duration,
};

use everytest_plugin_sdk::{PluginError, Result};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::{
    io::{AsyncBufReadExt, AsyncRead, BufReader},
    process::Command,
    sync::watch,
    time::timeout,
};

use crate::{
    browser::{Launch, PLATFORM_FLAGS},
    cdp::{Cdp, LET_GO},
    page::Page,
    process::{self, Process},
    socket::Remote,
    tab::World,
};

/// When something happened, in milliseconds of the clock that the app also has.
pub fn log(line: &str) {
    use std::io::Write;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs_f64() * 1000.0;
    if let Ok(mut file) = fs::File::options().create(true).append(true).open("/tmp/startlog.txt") {
        let _ = writeln!(file, "{now:.1} {line}");
    }
}

const PRELUDE: &str = include_str!("electron.js");
/// Node speaks to whoever connects, without sessions.
pub const NODE: &str = "";
/// How many of its last lines an app is quoted with when it does not start.
const QUOTED: usize = 8;
/// How long Node may take to pause before it is let go once more.
const PAUSE_TIMEOUT: Duration = Duration::from_millis(20);

#[derive(Clone, PartialEq, Eq, Hash, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Electron {
    /// Where the app starts.
    directory: PathBuf,
    /// Where the `electron` package is looked for, and in the folders around that.
    project: PathBuf,
    timeout: u64,
}

/// What an app has said so far on its way up.
#[derive(Default)]
struct Said {
    node: Option<String>,
    browser: Option<String>,
    last: VecDeque<String>,
    is_over: bool,
}

/// The process of an app that its own scripts run in.
pub struct Main(Arc<Cdp>);

impl Electron {
    fn executable(&self) -> Result<PathBuf> {
        let package = self.project.ancestors().map(|folder| folder.join("node_modules/electron")).find(|path| path.is_dir());
        let missing = || PluginError::invalid("the package `electron` is not installed here; pass `executablePath` to launch()");
        let package = package.ok_or_else(missing)?;
        let unfinished = |_| PluginError::invalid("the package `electron` has not downloaded its program; install it again");
        let program = fs::read_to_string(package.join("path.txt")).map_err(unfinished)?;
        let folder = env::var_os("ELECTRON_OVERRIDE_DIST_PATH").map_or_else(|| package.join("dist"), PathBuf::from);
        Ok(folder.join(program.trim()))
    }

    /// Starts an app and stops it before its first line, to get ready for what it does.
    pub async fn start(&self, launch: &Launch) -> Result<(Arc<Cdp>, Main, Process)> {
        let executable = launch.executable.clone().map_or_else(|| self.executable(), Ok)?;
        let mut command = Command::new(&executable);
        command
            .args(["--inspect-brk=0", "--remote-debugging-port=0"])
            .args(PLATFORM_FLAGS)
            .args(&launch.args)
            .current_dir(&self.directory)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        if let Some(env) = &launch.env {
            command.env_clear().envs(env);
        }
        // Editors made with Electron leave this to the programs they start.
        command.env_remove("ELECTRON_RUN_AS_NODE");
        let failed = |error: io::Error| PluginError::internal(format!("{}: {error}", executable.display()));
        log("spawn");
        let (process, errors) = process::spawn(&mut command).map_err(failed)?;
        let errors = errors.ok_or_else(|| PluginError::internal("the app has no stderr"))?;
        let node = Arc::default();
        let (say, mut said) = watch::channel(Said::default());
        tokio::spawn(listen(errors, say, Arc::clone(&node)));
        let starting = async {
            let address = heard(&mut said, |said| said.node.as_ref()).await?;
            log("node says its address");
            let main = Main(Remote::at(address, self.timeout).connect().await?);
            log("connected to node");
            *node.lock().unwrap() = Some(Arc::clone(&main.0));
            main.prepare(!launch.headed).await?;
            log("prepared");
            let address = heard(&mut said, |said| said.browser.as_ref()).await?;
            log("chromium says its address");
            let browser = Remote::at(address, self.timeout).connect().await?;
            log("connected to chromium");
            Ok((browser, main))
        };
        let started = timeout(Duration::from_millis(self.timeout), starting).await;
        let (cdp, main) = started.map_err(|_| {
            let heard = quote(&said.borrow().last);
            PluginError::timeout(format!("the app did not say within {} ms where it can be reached{heard}", self.timeout))
        })??;
        Ok((cdp, main, process))
    }
}

fn quote(lines: &VecDeque<String>) -> String {
    lines.iter().map(|line| format!("\n    {line}")).collect()
}

/// Waits until the app has said what `what` finds.
async fn heard(said: &mut watch::Receiver<Said>, what: impl Fn(&Said) -> Option<&String>) -> Result<String> {
    let known = said.wait_for(|said| said.is_over || what(said).is_some()).await.map_err(PluginError::internal)?;
    let ended = || PluginError::internal(format!("the app ended before it could be tested{}", quote(&known.last)));
    what(&known).cloned().ok_or_else(ended)
}

async fn listen(errors: impl AsyncRead + Unpin, say: watch::Sender<Said>, node: Arc<Mutex<Option<Arc<Cdp>>>>) {
    let mut lines = BufReader::new(errors).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        if line.starts_with("Waiting for the debugger to disconnect")
            && let Some(node) = &*node.lock().unwrap()
        {
            // It has answered before it says so, and that may not have been read yet.
            node.say_goodbye();
        }
        say.send_modify(|said| {
            if let Some(address) = line.strip_prefix("Debugger listening on ") {
                said.node.get_or_insert_with(|| address.to_owned());
            } else if let Some(address) = line.strip_prefix("DevTools listening on ") {
                said.browser.get_or_insert_with(|| address.to_owned());
            } else if !line.is_empty() {
                said.last.push_back(line);
                if said.last.len() > QUOTED {
                    said.last.pop_front();
                }
            }
        });
    }
    say.send_modify(|said| said.is_over = true);
}

impl Main {
    /// Runs our part in the pause before the first line of the app.
    async fn prepare(&self, is_hidden: bool) -> Result<()> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Paused {
            call_frames: Vec<CallFrame>,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct CallFrame {
            call_frame_id: String,
        }
        let node = &self.0;
        let mut events = node.subscribe(NODE);
        let sent = ["Debugger.enable", LET_GO].map(|method| node.send(Some(NODE), method, json!({})));
        let gone = || PluginError::closed("the app ended before it could be tested");
        let paused = loop {
            let Ok(event) = timeout(PAUSE_TIMEOUT, events.recv()).await else {
                // Node listens before it waits, and forgets that it was let go in between.
                drop(node.send(Some(NODE), LET_GO, json!({})));
                continue;
            };
            let event = event.ok_or_else(gone)?;
            if event.method == "Debugger.paused" {
                break event.parse::<Paused>()?;
            }
        };
        let frame = paused.call_frames.into_iter().next().ok_or_else(|| PluginError::internal("the app paused nowhere"))?;
        // Replies come in line with the events.
        tokio::spawn(async move { while events.recv().await.is_some() {} });
        for reply in sent {
            reply.await?;
        }
        let call = json!({ "callFrameId": frame.call_frame_id, "expression": format!("({PRELUDE})({is_hidden})") });
        log("paused");
        let ran: Value = node.request(Some(NODE), "Debugger.evaluateOnCallFrame", call).await?;
        log("prelude answered");
        if let Some(problem) = ran.get("exceptionDetails") {
            let problem = problem["exception"]["description"].as_str().unwrap_or("it threw something");
            return Err(PluginError::internal(format!("cannot prepare the app: {problem}")));
        }
        node.send(Some(NODE), "Debugger.disable", json!({})).await.map(drop)
    }

    /// The process as a page without a document, which runs scripts all the same.
    pub async fn page(&self) -> Result<Page> {
        let page = Page::service(&self.0, "main".to_owned(), NODE.to_owned(), String::new());
        let mut state = page.tab.state.subscribe();
        let known = state.wait_for(|state| state.closed || state.main().context(World::Page).is_some()).await;
        known.map(drop).map_err(PluginError::internal)?;
        Ok(page)
    }

    /// Lets the app go on to open its windows.
    pub async fn begin(&self) -> Result<()> {
        self.run("globalThis[Symbol.for('everytest')].start()").await
    }

    /// Asks the app to end, and waits until no code of its own runs any more.
    pub async fn quit(&self) {
        log("quit");
        // The answer never comes: Node takes the connection with it. It would come if nobody kept the promise.
        let quit = "(ours => ours.ending = new Promise(() => setImmediate(() => ours.electron.app.quit())))(globalThis[Symbol.for('everytest')])";
        let _ = self.0.send(Some(NODE), "Runtime.evaluate", json!({ "expression": quit, "awaitPromise": true })).await;
    }

    async fn run(&self, expression: &str) -> Result<()> {
        self.0.send(Some(NODE), "Runtime.evaluate", json!({ "expression": expression })).await.map(drop)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn the_last_answer_of_an_app_that_ends_is_heard() {
        let (node, _outgoing) = Cdp::new();
        let answer = node.send(Some(NODE), "Runtime.callFunctionOn", json!({}));
        let (say, _said) = watch::channel(Said::default());
        listen(&b"Waiting for the debugger to disconnect...\n"[..], say, Arc::new(Mutex::new(Some(Arc::clone(&node))))).await;
        node.hear(br#"{"id":1,"result":7}"#);
        assert_eq!(answer.await.unwrap().get(), "7");
    }

    #[tokio::test]
    async fn an_app_has_ended_when_its_node_is_gone() {
        let (node, _outgoing) = Cdp::new();
        let main = Main(Arc::clone(&node));
        let mut quit = std::pin::pin!(main.quit());
        assert!(timeout(PAUSE_TIMEOUT, &mut quit).await.is_err());
        node.end();
        assert!(timeout(PAUSE_TIMEOUT, quit).await.is_ok());
    }
}
