//! A running plugin, and calls to it.

use std::{
    collections::HashMap,
    env,
    path::PathBuf,
    process::Stdio,
    sync::{Arc, Mutex, PoisonError},
};

use everytest_protocol::{
    Hello, Json, Message, Method, PROTOCOL_VERSION, PluginError, Request, SessionId, read_frame, to_json, write_frame,
};
use serde_json::Value;
use tokio::{
    io::BufReader,
    process::{Child, Command},
    sync::{mpsc, oneshot},
};

type Answer = Result<Value, PluginError>;

#[derive(Default)]
struct Waiting {
    next: u64,
    callers: HashMap<u64, oneshot::Sender<Answer>>,
    /// Why there will be no more answers.
    failure: Option<PluginError>,
}

pub struct Plugin {
    requests: mpsc::UnboundedSender<Request>,
    waiting: Arc<Mutex<Waiting>>,
    process: tokio::sync::Mutex<Child>,
}

/// An executable named `everytest-<name>`: next to us, or on the path.
fn find(name: &str) -> PathBuf {
    let file = format!("everytest-{name}{}", env::consts::EXE_SUFFIX);
    let beside = env::current_exe().ok().and_then(|exe| Some(exe.parent()?.join(&file)));
    let on_path = env::var_os("PATH").unwrap_or_default();
    let mut candidates = beside.into_iter().chain(env::split_paths(&on_path).map(|folder| folder.join(&file)));
    candidates.find(|path| path.is_file()).unwrap_or_else(|| file.into())
}

impl Plugin {
    pub async fn start(name: &str) -> Result<Self, PluginError> {
        let executable = find(name);
        let mut process = Command::new(&executable)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|error| PluginError::internal(format!("cannot start the plugin {}: {error}", executable.display())))?;
        let (Some(mut input), Some(output)) = (process.stdin.take(), process.stdout.take()) else {
            return Err(PluginError::internal("the plugin has no stdin or stdout"));
        };
        let (requests, mut outgoing) = mpsc::unbounded_channel::<Request>();
        tokio::spawn(async move {
            while let Some(request) = outgoing.recv().await {
                if write_frame(&mut input, &request).await.is_err() {
                    break;
                }
            }
        });
        let waiting = Arc::new(Mutex::new(Waiting::default()));
        let (answered, name) = (Arc::clone(&waiting), name.to_owned());
        tokio::spawn(async move {
            let mut reader = BufReader::with_capacity(64 * 1024, output);
            let mut buffer = String::new();
            while let Ok(Some(message)) = read_frame::<Message, _>(&mut reader, &mut buffer).await {
                let caller = message.id.and_then(|id| lock(&answered).callers.remove(&id));
                if let Some(caller) = caller {
                    let result = message.result.map_or(Ok(Value::Null), |result| serde_json::from_str(result.get()));
                    let _ = caller.send(message.error.map_or_else(|| result.map_err(PluginError::internal), Err));
                }
            }
            let gone = PluginError::closed(format!("the {name} plugin stopped"));
            let mut waiting = lock(&answered);
            waiting.callers.drain().for_each(|(_, caller)| drop(caller.send(Err(gone.clone()))));
            waiting.failure = Some(gone);
        });
        let plugin = Self { requests, waiting, process: tokio::sync::Mutex::new(process) };
        plugin.request(Method::Hello, None, None, Some(to_json(&Hello { protocol: PROTOCOL_VERSION })?)).await?;
        Ok(plugin)
    }

    pub fn is_gone(&self) -> bool {
        lock(&self.waiting).failure.is_some()
    }

    pub async fn request(
        &self,
        method: Method,
        session: Option<SessionId>,
        action: Option<&str>,
        params: Option<Json>,
    ) -> Answer {
        let (caller, answer) = oneshot::channel();
        let id = {
            let mut waiting = lock(&self.waiting);
            if let Some(failure) = &waiting.failure {
                return Err(failure.clone());
            }
            waiting.next += 1;
            let id = waiting.next;
            waiting.callers.insert(id, caller);
            id
        };
        let _ = self.requests.send(Request { id, method, session, action: action.map(ToOwned::to_owned), params });
        answer.await.unwrap_or_else(|_| Err(PluginError::closed("the plugin stopped")))
    }

    /// Returns once it has put everything back.
    pub async fn stop(&self) {
        let _ = self.request(Method::Shutdown, None, None, None).await;
        let _ = self.process.lock().await.wait().await;
    }
}

fn lock(waiting: &Mutex<Waiting>) -> std::sync::MutexGuard<'_, Waiting> {
    waiting.lock().unwrap_or_else(PoisonError::into_inner)
}
