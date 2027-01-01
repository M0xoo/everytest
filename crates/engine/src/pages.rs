//! Holds the plugins that the config has for Studio, and passes on what Studio asks them: see `everytest_protocol::studio`.
//!
//! Studio writes a request per line to our stdin. First we say which plugins there are, then there is an answer to each.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use everytest_protocol::{
    ErrorCode, Json, Method, PluginError, SessionId, from_json,
    studio::{AGREE, Begun, KIND, PAGES, Pages, Place, REFUSE, Reply, START, There, Wish},
};
use serde::Serialize;
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader, stdin, stdout},
    sync::{Mutex, mpsc},
    task::JoinSet,
    time::timeout,
};

use crate::{
    Engine, Error, Options, Result, event, keeper,
    plugin::{Plugin, content, is_ours, locate},
    report::Chosen,
    trust::{self, Named, Question},
};

/// How long one answer may take.
const SOON: Duration = Duration::from_secs(10);
/// The same for `open`, which may have to sign in somewhere.
const PATIENCE: Duration = Duration::from_secs(60);

type Answer<T> = std::result::Result<T, PluginError>;

/// What the config says about the pages of Studio.
pub(crate) struct Config {
    pub plugins: Vec<Chosen>,
    pub secrets: Option<Chosen>,
    pub by: PathBuf,
    pub root: PathBuf,
}

struct Host {
    config: Config,
    env: HashMap<String, String>,
    goes_by_lock: bool,
    place: Place,
    plugins: Vec<Mutex<State>>,
}

#[derive(Default)]
enum State {
    #[default]
    New,
    Asks(Question),
    Open(Arc<Plugin>, SessionId),
}

pub async fn serve(directory: PathBuf, env: HashMap<String, String>) -> Result<()> {
    let (answers, mut outbox) = mpsc::unbounded_channel::<String>();
    let writing = tokio::spawn(async move {
        let mut out = stdout();
        while let Some(line) = outbox.recv().await {
            if out.write_all(line.as_bytes()).await.is_err() || out.flush().await.is_err() {
                break;
            }
        }
    });
    let mut engine = Engine::new(directory)?;
    let config = engine.for_studio(Options { env: env.clone(), ..Options::default() }).await;
    let config = match config {
        Ok(config) => config,
        Err(error) => {
            say(&answers, &There { plugins: Vec::new(), problem: Some(error.to_string()) });
            drop(answers);
            let _ = writing.await;
            return Ok(());
        }
    };
    say(&answers, &There { plugins: config.plugins.iter().map(|plugin| plugin.name.clone()).collect(), problem: None });
    let known = event::run(config.root.clone(), env.clone()).await;
    let host = Arc::new(Host {
        place: Place {
            options: Default::default(),
            directory: Some(config.root.clone()),
            project: known.project,
            branch: known.branch,
        },
        goes_by_lock: env.contains_key("CI") || env.contains_key("EVERYTEST_ON"),
        plugins: config.plugins.iter().map(|_| Mutex::default()).collect(),
        config,
        env,
    });
    let mut asked = JoinSet::new();
    let mut lines = BufReader::new(stdin()).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        let Ok(wish) = serde_json::from_str::<Wish>(&line) else { continue };
        let (host, answers) = (Arc::clone(&host), answers.clone());
        asked.spawn(async move {
            let answer = host.answer(&wish).await;
            let (result, error) = answer.map_or_else(|error| (None, Some(error)), |answer| (answer, None));
            say(&answers, &Reply { id: wish.id, result, error });
        });
    }
    asked.shutdown().await;
    if let Some(host) = Arc::into_inner(host) {
        let mut ending = JoinSet::new();
        for plugin in host.plugins {
            if let State::Open(plugin, _) = plugin.into_inner()
                && let Some(plugin) = Arc::into_inner(plugin)
            {
                ending.spawn(plugin.hang_up(SOON));
            }
        }
        ending.join_all().await;
    }
    drop(answers);
    let _ = writing.await;
    Ok(())
}

fn say(answers: &mpsc::UnboundedSender<String>, what: &impl Serialize) {
    if let Ok(line) = serde_json::to_string(what) {
        let _ = answers.send(line + "\n");
    }
}

fn wrong(error: impl ToString) -> PluginError {
    PluginError::invalid(error.to_string())
}

fn to_json(value: &impl Serialize) -> Answer<Option<Json>> {
    serde_json::value::to_raw_value(value).map(Some).map_err(wrong)
}

impl Host {
    async fn answer(&self, wish: &Wish) -> Answer<Option<Json>> {
        let missing = || wrong(format!("the config has no plugin {} for Studio", wish.plugin));
        let (state, chosen) = self.plugins.get(wish.plugin).zip(self.config.plugins.get(wish.plugin)).ok_or_else(missing)?;
        match &*wish.action {
            START | AGREE | REFUSE => {
                let mut state = state.lock().await;
                if wish.action == REFUSE {
                    self.refuse(chosen).map_err(wrong)?;
                    if let State::Open(plugin, _) = std::mem::take(&mut *state)
                        && let Some(plugin) = Arc::into_inner(plugin)
                    {
                        plugin.hang_up(SOON).await;
                    }
                }
                if wish.action == AGREE
                    && let State::Asks(question) = std::mem::take(&mut *state)
                {
                    question.agree().map_err(wrong)?;
                }
                match self.begin(chosen).await {
                    Ok((plugin, session, pages)) => {
                        *state = State::Open(plugin, session);
                        to_json(&Begun::Pages(pages))
                    }
                    Err(Error::Asks(question)) => {
                        let what = question.what().to_owned();
                        *state = State::Asks(question);
                        to_json(&Begun::Asks(what))
                    }
                    Err(error) => {
                        *state = State::New;
                        Err(wrong(error))
                    }
                }
            }
            action => {
                // Not held while it answers, so that one slow page does not stop another.
                let (plugin, session) = match &*state.lock().await {
                    State::Open(plugin, session) => (Arc::clone(plugin), *session),
                    _ => return Err(PluginError::new(ErrorCode::Closed, format!("{} is not started", chosen.name))),
                };
                call(&plugin, session, action, &wish.params).await
            }
        }
    }

    async fn begin(&self, chosen: &Chosen) -> Result<(Arc<Plugin>, SessionId, Pages)> {
        let Config { by, root, secrets, .. } = &self.config;
        let Chosen { name, mut options } = chosen.clone();
        let program = locate(&name, root).ok_or_else(|| Error::Setup(format!("there is no plugin \"{name}\" for Studio")))?;
        self.trusts(&name, by, root, &program)?;
        keeper::keep(secrets.clone(), by, root, self.goes_by_lock)?;
        let failed = |problem: String| Error::Setup(format!("the plugin {name}: {problem}"));
        let plugin = Plugin::start(&program, &name).await?;
        if !plugin.manifest.kinds.iter().any(|kind| kind == KIND) {
            return Err(failed(format!("its `kinds` do not have \"{KIND}\"")));
        }
        plugin.manifest.accepts(options.keys()).map_err(|error| failed(error.message))?;
        keeper::fill(&mut options, &self.env, |_| {}).await.map_err(failed)?;
        let Place { directory, project, branch, .. } = &self.place;
        let place = Place { options, directory: directory.clone(), project: project.clone(), branch: branch.clone() };
        let opened = timeout(PATIENCE, plugin.open(&place)).await;
        let opened = opened.map_err(|_| failed(format!("it did not open in {} s", PATIENCE.as_secs())))?;
        let (session, _) = opened.map_err(|error| failed(error.message))?;
        let pages = call(&plugin, session, PAGES, &None).await.and_then(|pages| from_json(pages.as_deref()));
        Ok((Arc::new(plugin), session, pages.map_err(|error| failed(error.message))?))
    }

    fn refuse(&self, Chosen { name, .. }: &Chosen) -> Result<()> {
        let Config { by, root, .. } = &self.config;
        let Some(program) = locate(name, root) else { return Ok(()) };
        if is_ours(&program) {
            return Err(Error::Setup(format!("{name} is a part of EveryTest. Take it out of the config")));
        }
        let content = content(name, root, &program).map_err(Error::io(format!("cannot read {}", program.display())))?;
        trust::take_back(&Named { name, content: &content, by })
    }

    fn trusts(&self, name: &str, by: &Path, root: &Path, program: &Path) -> Result<()> {
        if is_ours(program) {
            return Ok(());
        }
        let content = content(name, root, program).map_err(Error::io(format!("cannot read {}", program.display())))?;
        let named = Named { name, content: &content, by };
        trust::check(&named, self.goes_by_lock)?;
        if self.goes_by_lock { Ok(()) } else { trust::lock(&named, None) }
    }
}

async fn call(plugin: &Plugin, session: SessionId, action: &str, params: &Option<Json>) -> Answer<Option<Json>> {
    let answer = timeout(SOON, plugin.ask(Method::Call, Some(session), Some(action), params)).await;
    answer.unwrap_or_else(|_| Err(PluginError::new(ErrorCode::Timeout, format!("it did not answer in {} s", SOON.as_secs()))))
}
