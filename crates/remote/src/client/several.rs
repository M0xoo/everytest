//! One run on several machines at once.

use std::{
    collections::{HashMap, HashSet},
    path::Path,
    sync::{Arc, Mutex},
    time::Duration,
};

use everytest_engine::{
    Engine, Error, Options, Output, Result,
    parts::Line,
    share::{Machine as Hand, Machines, News},
};
use futures_util::future::join_all;
use serde_json::json;
use tokio::{
    join,
    sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel},
    time::timeout,
};

use super::{Ending, Link, Run, Show, Variables, agree_to_commands, new_name, tell, unprefixed};
use crate::{machines, wire::Order};

/// How long a machine that is given up may take to hear that.
const FAREWELL: Duration = Duration::from_secs(10);

/// The part of one machine.
pub(super) struct Part {
    machine: usize,
    news: UnboundedSender<(usize, News)>,
    /// Closed once the machine is given up.
    more: UnboundedReceiver<Vec<Line>>,
    /// All lines of the list, and how many of them were sent over this connection.
    lines: Vec<Line>,
    sent: usize,
    pub is_given_up: bool,
    /// What other machines had changed here when this one began to bring its files.
    pub changed: HashMap<String, String>,
    /// The hashes of the files that machines changed here. Who has it brings files home.
    pub home: Arc<tokio::sync::Mutex<HashMap<String, String>>>,
}

impl Part {
    pub fn tell(&self, news: News) {
        // Nobody listens once the run is over.
        let _ = self.news.send((self.machine, news));
    }

    /// Waits for more to do; `false` if there will never be any.
    pub async fn wait(&mut self) -> bool {
        match self.more.recv().await {
            Some(lines) => self.lines.extend(lines),
            None => self.is_given_up = true,
        }
        !self.is_given_up
    }

    /// Another connection knows nothing of what was sent.
    pub fn start_again(&mut self) {
        self.sent = 0;
    }

    /// What the machine was not told yet.
    pub fn next(&mut self, run: &str) -> Option<Order> {
        let from = std::mem::replace(&mut self.sent, self.lines.len());
        (from < self.lines.len()).then(|| Order::Tests { run: run.to_owned(), from, lines: self.lines[from..].to_vec() })
    }
}

/// Shares tests between the first `count` machines that `on` names and that answer.
pub async fn check_several(
    on: &str,
    count: usize,
    directory: &Path,
    options: Options,
    given: Variables,
    show: &Show<'_>,
) -> Result<Ending> {
    let (sender, news) = unbounded_channel();
    // Every machine finds the same to warn about.
    let warned = Mutex::new(HashSet::new());
    let shows: Vec<_> = (0..count).map(|machine| shown(machine, sender.clone(), &warned, show)).collect();
    let mut runs = Vec::new();
    for shown in &shows {
        runs.push(Run::new(on, on, directory, new_name(), shown)?);
    }
    let place = machines::find(on, &runs[0].directory)?;
    if let Some(file) = &place.file {
        agree_to_commands(&place.machines, file)?;
    }
    if place.machines.len() < count {
        return Err(Error::Setup(format!("\"{on}\" names {} machines, and not {count}", place.machines.len())));
    }
    let mut here = options.clone();
    here.env.insert("EVERYTEST_ON".to_owned(), on.to_owned());
    here.env.extend(given.clone());
    let mut engine = Engine::new(unprefixed(&directory.canonicalize().unwrap_or_else(|_| directory.to_owned())))?;
    let mut waiting = place.machines.into_iter();
    let connect = async {
        let mut there = Vec::new();
        while there.len() < count {
            let asked: Vec<_> = waiting.by_ref().take(count - there.len()).collect();
            if asked.is_empty() {
                break;
            }
            let run = &runs[0];
            let links = join_all(asked.iter().map(|one| Link::open(one, place.file.as_deref(), &run.project, &run.root))).await;
            for (machine, link) in asked.into_iter().zip(links) {
                match link {
                    Ok(link) => there.push((machine, link)),
                    Err(trouble) => tell(show, format!("  ! {trouble}")),
                }
            }
        }
        there
    };
    // What is wrong with the config or the tests is said by the run.
    let can_wait = async { here.keep_after.is_some() && engine.has_one_goal(here.clone()).await.unwrap_or_default() };
    let (mut there, can_wait) = join!(connect, can_wait);
    if there.is_empty() {
        return Err(Error::Setup(format!("none of the machines of \"{on}\" answers")));
    }
    if can_wait {
        // There is nothing to share, and if it fails it waits there for the next run.
        let (machine, link) = there.swap_remove(0);
        tell(show, format!("  Running on {}, as it is a single test", machine.name));
        let mut run = Run::new(on, on, directory, new_name(), show)?;
        (run.file, run.machine, run.link) = (place.file, Some(machine), Some(link));
        (run.config, run.overrides) = (options.config.clone(), options.overrides.clone());
        (run.options, run.given) = (Some(options), given);
        return run.finish().await;
    }
    let names: Vec<_> = there.iter().map(|(machine, _)| machine.name.as_str()).collect();
    tell(show, format!("  Running on {}", names.join(", ")));

    let home = Arc::default();
    let mut hands = Vec::new();
    let mut parts = Vec::new();
    for (machine, (mut run, (named, link))) in runs.into_iter().zip(there).enumerate() {
        let (list, more) = unbounded_channel();
        hands.push(Hand { name: named.name.clone(), list });
        run.file.clone_from(&place.file);
        run.machine = Some(named);
        run.link = Some(link);
        (run.config, run.overrides) = (options.config.clone(), options.overrides.clone());
        run.options = Some(for_one(&options));
        run.given = given.clone();
        run.part = Some(Part {
            machine,
            news: sender.clone(),
            more,
            lines: Vec::new(),
            sent: 0,
            is_given_up: false,
            changed: HashMap::new(),
            home: Arc::clone(&home),
        });
        let sender = sender.clone();
        parts.push(async move {
            let ending = run.finish().await;
            let news = match &ending {
                Ok(Ending::Passed | Ending::Failed) => News::Over(Ok(())),
                Ok(Ending::Stopped) => News::Stopped,
                Ok(Ending::Lost) => News::Over(Err("the connection is lost for good".to_owned())),
                Err(error) => News::Over(Err(error.to_string())),
            };
            let _ = sender.send((machine, news));
            matches!(ending, Ok(Ending::Stopped))
        });
    }

    here.keep_after = None;
    let (printer, mut printed) = unbounded_channel();
    let whole = async {
        let print = async {
            while let Some(output) = printed.recv().await {
                show(output);
            }
        };
        join!(engine.share(here, Machines { all: hands, news }, printer), print).0
    };
    let parts = join_all(parts);
    tokio::pin!(whole, parts);
    let (outcome, stopped) = tokio::select! {
        outcome = &mut whole => (outcome, timeout(FAREWELL, parts).await.unwrap_or_default()),
        stopped = &mut parts => (whole.await, stopped),
    };
    // Those that were given up were stopped as well, but others were not.
    if !stopped.is_empty() && stopped.iter().all(|stopped| *stopped) {
        return Ok(Ending::Stopped);
    }
    Ok(if outcome? { Ending::Passed } else { Ending::Failed })
}

/// What a machine is asked for: all that the run here could need, of which the list says what runs there.
fn for_one(options: &Options) -> Options {
    let mut options = options.clone();
    options.part = Some("".into());
    options.keep_after = None;
    options.last_failed = false;
    options.only_changed = None;
    options.shuffle = None;
    options.watch = false;
    options.record = false;
    options.interactive = false;
    if !options.overrides.is_object() {
        options.overrides = json!({});
    }
    options.overrides["reporter"] = json!([["null"]]);
    options
}

/// Hands on what a machine says.
fn shown<'s>(
    machine: usize,
    news: UnboundedSender<(usize, News)>,
    warned: &'s Mutex<HashSet<String>>,
    show: &'s Show<'s>,
) -> impl Fn(Output) + Sync + 's {
    move |output| {
        let news = |said| drop(news.send((machine, said)));
        match output {
            Output::Ran { name, run, is_over } => news(News::Ran { name, run, is_over }),
            Output::Idle { workers, lines, now } => news(News::Idle { workers, lines, now }),
            Output::Err(text) if text.starts_with("  ! ") && !warned.lock().unwrap().insert(text.clone()) => {}
            output => show(output),
        }
    }
}
