//! Every app has a copy of this program for itself, on a desktop of its own. UI Automation cannot look at several windows at
//! once in one process: now and then it frees something twice, and the process ends.

use std::{
    collections::HashMap,
    io::{self, BufRead, BufReader, PipeReader, PipeWriter, Write},
    process,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    thread,
    time::Duration,
};

use everytest_plugin_sdk::{
    Action, Events, Forecast, Json, Plugin, PluginError, Result, SessionId, Setting, from_json, phases::note, to_json,
};
use everytest_protocol::{Message, Method, Request};
use serde_json::value::RawValue;
use tokio::{
    sync::oneshot,
    time::{Instant, sleep},
};

use super::hidden;
use crate::session::Desktop;

const ENDS_WITHIN: Duration = Duration::from_secs(1);

#[derive(Default)]
pub struct Copies {
    /// Those that no session has are free.
    all: Mutex<Vec<Arc<Copy>>>,
}

pub struct Session {
    copy: Arc<Copy>,
    id: SessionId,
}

impl Plugin for Copies {
    type Session = Session;

    fn name(&self) -> &str {
        Desktop.name()
    }

    fn version(&self) -> &str {
        Desktop.version()
    }

    fn actions(&self) -> Vec<Action> {
        Desktop.actions()
    }

    fn options(&self) -> Option<Vec<Setting>> {
        Desktop.options()
    }

    async fn prepare(&self, forecast: Forecast) -> Result<()> {
        let mut all = self.all.lock().unwrap();
        while all.len() < forecast.at_once.min(forecast.sessions) {
            all.push(Copy::start()?);
        }
        Ok(())
    }

    async fn open(&self, config: Option<&RawValue>, _: Events) -> Result<Session> {
        let copy = self.free()?;
        let id = copy.ask(Method::Open, None, None, config).await?;
        Ok(Session { id: from_json(Some(&id))?, copy })
    }

    async fn call(&self, session: &Session, action: &str, params: Option<&RawValue>) -> Result<Json> {
        session.copy.ask(Method::Call, Some(session.id), Some(action), params).await
    }

    async fn close(&self, session: &Session) -> Result<()> {
        if session.copy.is_there() {
            session.copy.ask(Method::Close, Some(session.id), None, None).await?;
        }
        Ok(())
    }

    /// Waits until all copies have ended and nothing of them is left.
    async fn shutdown(&self) {
        let all: Vec<_> = self.all.lock().unwrap().drain(..).map(|copy| Arc::clone(&copy.waiting)).collect();
        let end = Instant::now() + ENDS_WITHIN;
        while all.iter().any(|waiting| waiting.lock().unwrap().is_some()) && Instant::now() < end {
            sleep(Duration::from_millis(1)).await;
        }
    }
}

impl Copies {
    fn free(&self) -> Result<Arc<Copy>> {
        let mut all = self.all.lock().unwrap();
        all.retain(|copy| copy.is_there());
        if let Some(free) = all.iter().find(|copy| Arc::strong_count(copy) == 1) {
            return Ok(Arc::clone(free));
        }
        let copy = Copy::start()?;
        all.push(Arc::clone(&copy));
        Ok(copy)
    }
}

/// Who waits for which answer. None once the copy is gone.
type Waiting = Arc<Mutex<Option<HashMap<u64, oneshot::Sender<Message>>>>>;

/// It ends when nobody has this any more, as its input does then.
struct Copy {
    input: Mutex<PipeWriter>,
    waiting: Waiting,
    asked: AtomicU64,
}

impl Copy {
    fn start() -> Result<Arc<Self>> {
        static STARTED: AtomicU64 = AtomicU64::new(0);
        let desktop = format!("{}{}-{}", hidden::NAME, process::id(), STARTED.fetch_add(1, Ordering::Relaxed));
        let failed = |error| PluginError::internal(format!("cannot start a process for the app: {error}"));
        let (input, output) = (io::pipe().map_err(failed)?, io::pipe().map_err(failed)?);
        let waiting = Waiting::new(Mutex::new(Some(HashMap::new())));
        let copy = Self { input: Mutex::new(input.1), waiting: Arc::clone(&waiting), asked: AtomicU64::new(0) };
        thread::spawn(move || {
            if let Err(error) = hidden::run_there(&desktop, input.0, output.1, || listen(output.0, &waiting)) {
                eprintln!("{}", failed(error).message);
            }
            waiting.lock().unwrap().take();
        });
        Ok(Arc::new(copy))
    }

    fn is_there(&self) -> bool {
        self.waiting.lock().unwrap().is_some()
    }

    async fn ask(
        &self,
        method: Method,
        session: Option<SessionId>,
        action: Option<&str>,
        params: Option<&RawValue>,
    ) -> Result<Json> {
        let gone = || PluginError::closed("the process that uses the app ended");
        let (began, id) = (Instant::now(), self.asked.fetch_add(1, Ordering::Relaxed));
        let request =
            Request { id, method, session, action: action.map(ToOwned::to_owned), params: params.map(ToOwned::to_owned) };
        let mut line = serde_json::to_vec(&request).map_err(PluginError::internal)?;
        line.push(b'\n');
        let (answer, answered) = oneshot::channel();
        self.waiting.lock().unwrap().as_mut().ok_or_else(gone)?.insert(id, answer);
        self.input.lock().unwrap().write_all(&line).map_err(|_| gone())?;
        let answer = answered.await.map_err(|_| gone())?;
        for phase in answer.phases {
            note(&phase.kind, phase.detail, began + milliseconds(phase.at), milliseconds(phase.ms));
        }
        answer.error.map_or_else(|| answer.result.map_or_else(|| to_json(&()), Ok), Err)
    }
}

fn milliseconds(count: f64) -> Duration {
    Duration::try_from_secs_f64(count / 1000.0).unwrap_or_default()
}

/// Hands on what a copy answers until it ends.
fn listen(output: PipeReader, waiting: &Mutex<Option<HashMap<u64, oneshot::Sender<Message>>>>) {
    for line in BufReader::new(output).lines().map_while(io::Result::ok) {
        let Ok(message) = serde_json::from_str::<Message>(&line) else { continue };
        let asker = message.id.and_then(|id| waiting.lock().unwrap().as_mut()?.remove(&id));
        if let Some(asker) = asker {
            // Who asked may have gone.
            let _ = asker.send(message);
        }
    }
}
