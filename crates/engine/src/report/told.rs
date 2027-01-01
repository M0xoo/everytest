//! Reports that plugins write. They hear what happens in a run, and nothing they say changes how it went.

use std::{
    collections::{HashMap, HashSet, VecDeque},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use everytest_protocol::{
    Method, PluginError,
    connection::Target,
    from_json,
    report::{Closing, KIND},
};
use serde_json::{Map, Value};
use tokio::{
    sync::{
        mpsc::{self, error::TrySendError},
        oneshot::error::TryRecvError,
    },
    task::JoinHandle,
    time::timeout,
};

use crate::{
    Error, Event, Result, event, keeper,
    output::Console,
    plugin::{Plugin, content, is_ours, locate, received},
    plugins,
    trust::{self, Named},
};

/// How long a report may take to begin, and once the tests are over.
const PATIENCE: Duration = Duration::from_secs(60);
/// How many events may wait for a report. Tests never do, so one that is slower than they are is ended.
const MOST_BEHIND: usize = 20_000;
/// The same for what these events take, in bytes.
const MOST_WAITING: usize = 64 << 20;

/// A plugin that the config or the command line names.
#[derive(Debug, Clone, PartialEq)]
pub struct Chosen {
    pub name: String,
    pub options: Map<String, Value>,
}

impl Chosen {
    /// What an entry of the config names: a plugin, or `{ plugin: name, … }` with its options.
    pub fn read(given: &Value, field: &str) -> Result<Option<Self>> {
        match given {
            Value::Null => Ok(None),
            Value::String(name) => Ok(Some(Self { name: name.clone(), options: Map::new() })),
            Value::Object(fields) if fields.get("plugin").is_some_and(Value::is_string) => {
                let mut options = fields.clone();
                let name = options.remove("plugin").and_then(|name| name.as_str().map(str::to_owned)).unwrap_or_default();
                Ok(Some(Self { name, options }))
            }
            _ => Err(Error::Setup(format!(
                "`{field}` in the config is a plugin: './tools/ours.mjs', or {{ plugin: './tools/ours.mjs' }}"
            ))),
        }
    }
}

/// What there is to say about the run, for whoever asks first.
pub type Known = Arc<tokio::sync::OnceCell<event::Run>>;

/// A report that is told what happens.
pub struct Told {
    name: String,
    events: mpsc::Sender<Arc<Event>>,
    has_missed: AtomicBool,
    writing: JoinHandle<std::result::Result<Closing, String>>,
}

impl Told {
    /// Starts the plugin without waiting for it. `by` is the config, if that is what names it.
    pub fn begin(
        chosen: &Chosen,
        by: Option<&Path>,
        root: &Path,
        env: &HashMap<String, String>,
        console: &Console,
    ) -> Result<Self> {
        let Chosen { name, options } = chosen.clone();
        // Who runs this agreed to the programs that stand in for others already.
        let stands_in = plugins::replacement(&name);
        let by = by.filter(|_| stands_in.is_none());
        let program = stands_in.or_else(|| locate(&name, root));
        let program = program.ok_or_else(|| Error::Setup(format!("there is no plugin \"{name}\" for a report")))?;
        let by = by.filter(|_| !is_ours(&program)).map(Path::to_owned);
        let content = match &by {
            Some(_) => content(&name, root, &program).map_err(Error::io(format!("cannot read {}", program.display())))?,
            None => Vec::new(),
        };
        if let Some(by) = &by {
            // Who runs tests on another machine agreed on their own.
            let goes_by_lock = env.contains_key("CI") || env.contains_key("EVERYTEST_ON");
            trust::check(&Named { name: &name, content: &content, by }, goes_by_lock)?;
        }
        let (events, inbox) = mpsc::channel(MOST_BEHIND);
        let (root, env, console, known) = (root.to_owned(), env.clone(), console.clone(), console.known());
        let writing = tokio::spawn({
            let name = name.clone();
            async move {
                let plugin = Plugin::start(&program, &name).await.map_err(|error| error.to_string())?;
                if !plugin.manifest.kinds.iter().any(|kind| kind == KIND) {
                    return Err(format!("its `kinds` do not have \"{KIND}\""));
                }
                if let Some(by) = &by {
                    let named = Named { name: &name, content: &content, by };
                    trust::lock(&named, Some(&plugin.manifest.version)).map_err(|error| error.to_string())?;
                }
                plugin.manifest.accepts(options.keys()).map_err(|error| error.message)?;
                let mut options = options;
                keeper::fill(&mut options, &env, |value| console.mask().add(value)).await?;
                let plugin = Ended(plugin);
                tell(&plugin.0, Target { directory: root.clone(), options }, inbox, (root, env), &known).await
            }
        });
        Ok(Self { name, events, has_missed: AtomicBool::new(false), writing })
    }

    pub fn hear(&self, event: &Arc<Event>) {
        if let Err(TrySendError::Full(_)) = self.events.try_send(Arc::clone(event)) {
            self.has_missed.store(true, Ordering::Relaxed);
            self.writing.abort();
        }
    }

    /// Waits for the report to be written, and answers with what it says, or its name and what went wrong.
    pub async fn finish(self) -> std::result::Result<Closing, String> {
        let Self { name, events, has_missed, mut writing } = self;
        drop(events);
        if has_missed.into_inner() {
            return Err(format!("{name}: {}", too_slow()));
        }
        let written = match timeout(PATIENCE, &mut writing).await {
            Ok(written) => written.map_err(|error| error.to_string()).flatten(),
            Err(_) => {
                writing.abort();
                Err(format!("it was not done {}s after the tests", PATIENCE.as_secs()))
            }
        };
        written.map_err(|problem| format!("{name}: {problem}"))
    }
}

/// A report that is over, or given up, has nothing to clean up that is worth a wait.
struct Ended(Plugin);

impl Drop for Ended {
    fn drop(&mut self) {
        self.0.kill();
    }
}

fn too_slow() -> String {
    format!("it was too slow, and ended: more than {MOST_BEHIND} events or {} MB waited for it", MOST_WAITING >> 20)
}

async fn tell(
    plugin: &Plugin,
    target: Target,
    mut events: mpsc::Receiver<Arc<Event>>,
    (root, env): (PathBuf, HashMap<String, String>),
    known: &Known,
) -> std::result::Result<Closing, String> {
    let shown = |error: PluginError| error.message;
    let opened = timeout(PATIENCE, plugin.open(&target)).await;
    let (session, _) = opened.map_err(|_| format!("`open` was not answered in {}s", PATIENCE.as_secs()))?.map_err(shown)?;
    let wanted: HashSet<_> = plugin.manifest.actions.iter().map(|action| action.name.as_str()).collect();
    let send = |event: &Event| {
        let mut params = serde_json::to_value(event).unwrap_or_default();
        params.as_object_mut().and_then(|params| params.remove("event"));
        let size = params.to_string().len();
        plugin.send(Method::Call, Some(session), Some(event.name()), &params).map(|answer| (size, answer))
    };
    let (mut answers, mut waiting) = (VecDeque::new(), 0);
    let mut closing = None;
    if wanted.contains("run") {
        let run = known.get_or_init(|| event::run(root, env)).await.clone();
        let answer = send(&Event::Run(run)).map_err(shown)?;
        waiting += answer.0;
        answers.push_back(answer);
    }
    while let Some(event) = events.recv().await {
        if wanted.contains(event.name()) {
            let answer = send(&event).map_err(shown)?;
            if matches!(*event, Event::Finished { .. }) {
                closing = Some(answer.1);
                continue;
            }
            waiting += answer.0;
            answers.push_back(answer);
            // What was answered is done with.
            while let Some((size, answer)) = answers.front_mut() {
                let answered = match answer.try_recv() {
                    Err(TryRecvError::Empty) => break,
                    Ok(answered) => received(Ok(answered)),
                    Err(TryRecvError::Closed) => return Err("the plugin stopped".to_owned()),
                };
                answered.map_err(shown)?;
                waiting -= *size;
                answers.pop_front();
            }
            if answers.len() > MOST_BEHIND || waiting > MOST_WAITING {
                return Err(too_slow());
            }
        }
    }
    for (_, answer) in answers {
        received(answer.await).map_err(shown)?;
    }
    let closing: Option<Closing> = match closing {
        Some(answer) => from_json(received(answer.await).map_err(shown)?.as_deref()).map_err(shown)?,
        None => None,
    };
    plugin.ask(Method::Close, Some(session), None, &()).await.map_err(shown)?;
    Ok(closing.unwrap_or_default())
}
