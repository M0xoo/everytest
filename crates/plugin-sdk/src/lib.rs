//! Write a plugin by implementing [`Plugin`] and calling [`serve`] from `main`.
//!
//! The SDK owns the wire: framing, the handshake, sessions and concurrency. Every request runs in
//! its own task, so a slow call never blocks another session.

mod pattern;
pub mod phases;
pub mod program;

use std::{
    collections::HashMap,
    future::{Future, poll_fn},
    io, mem,
    pin::pin,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
};

pub use everytest_protocol::{
    Action, ActionKind, Destination, END_FILM, ErrorCode, FILM, Forecast, Json, Lost, Manifest, PluginError, SCREENSHOT,
    Selected, SessionId, Setting, Setup, Shot, Typed, Usage, VIEW, View, agent, alert, chat, ci, connection, event, files,
    from_json, is_here, machines, news, publisher, report, sign_in, storage, to_json,
};
use everytest_protocol::{Message, Method, PROTOCOL_VERSION, Request, TYPING_INTO, read_frame, write_frame};
pub use pattern::Pattern;
use serde_json::value::RawValue;
use tokio::{
    io::{AsyncBufRead, BufReader},
    sync::{mpsc, oneshot},
    task::JoinSet,
};

pub type Result<T> = std::result::Result<T, PluginError>;

/// The list for [`Plugin::options`], from names and what each is.
pub fn settings(list: &[(&str, &str)]) -> Option<Vec<Setting>> {
    let setting =
        |(name, description): &(&str, &str)| Setting { name: (*name).to_owned(), description: (*description).to_owned() };
    Some(list.iter().map(setting).collect())
}

pub trait Plugin: Send + Sync + 'static {
    type Session: Send + Sync + 'static;

    fn name(&self) -> &str;
    fn version(&self) -> &str;
    fn actions(&self) -> Vec<Action>;

    /// What it is besides something to test, such as [`connection::KIND`].
    fn kinds(&self) -> Vec<String> {
        Vec::new()
    }

    /// For a sandbox: what people read about it before a run.
    fn about(&self) -> &str {
        ""
    }

    /// Variables of the environment that are for it alone, such as a token.
    fn keeps(&self) -> Vec<String> {
        Vec::new()
    }

    /// What can be set where it is named. EveryTest refuses everything else, unless this is `None`.
    fn options(&self) -> Option<Vec<Setting>> {
        None
    }

    /// Gets slow work for coming sessions out of the way. Each forecast replaces the one before.
    fn prepare(&self, _forecast: Forecast) -> impl Future<Output = Result<()>> + Send {
        async { Ok(()) }
    }

    /// Starts a session that shares no state with any other.
    fn open(&self, config: Option<&RawValue>, events: Events) -> impl Future<Output = Result<Self::Session>> + Send;

    fn call(&self, session: &Self::Session, action: &str, params: Option<&RawValue>)
    -> impl Future<Output = Result<Json>> + Send;

    fn close(&self, session: &Self::Session) -> impl Future<Output = Result<()>> + Send;

    /// Releases what outlives sessions, such as a shared process.
    fn shutdown(&self) -> impl Future<Output = ()> + Send {
        async {}
    }
}

/// Reports what happens in a session between calls.
#[derive(Clone)]
pub struct Events {
    session: SessionId,
    out: mpsc::UnboundedSender<Message>,
}

impl Events {
    /// Reports to nobody, for tests of a plugin.
    pub fn unheard() -> Self {
        Self { session: 0, out: mpsc::unbounded_channel().0 }
    }

    pub fn emit(&self, event: &str, data: Json) {
        // The engine is gone when this fails, and the plugin is about to stop.
        let _ = self.out.send(Message {
            event: Some(event.to_owned()),
            session: Some(self.session),
            data: Some(data),
            ..Message::default()
        });
    }
}

tokio::task_local! {
    /// Of the session whose action goes on.
    static CALLED: Events;
}

/// Says where the text of the action that goes on is about to go, for a step that fails or hangs after that. It has to be all of the
/// text, and is said by the task that [`Plugin::call`] runs in.
pub fn types_into(text: &str, is_secret: bool) {
    let destination = Destination { text: text.to_owned(), is_secret };
    if let Ok(data) = to_json(&destination) {
        let _ = CALLED.try_with(|events| events.emit(TYPING_INTO, data));
    }
}

struct Server<P: Plugin> {
    plugin: P,
    sessions: Mutex<HashMap<SessionId, Arc<P::Session>>>,
    next_session: AtomicU64,
    out: mpsc::UnboundedSender<Message>,
}

/// Serves `plugin` over stdin and stdout until the engine disconnects or shuts it down.
/// Answers a call that panicked, as whoever asked would wait for ever.
struct Panic {
    id: u64,
    out: mpsc::UnboundedSender<Message>,
}

impl Drop for Panic {
    fn drop(&mut self) {
        if std::thread::panicking() {
            let error = Some(PluginError::internal("the plugin panicked"));
            let _ = self.out.send(Message { id: Some(self.id), error, ..Message::default() });
        }
    }
}

pub async fn serve<P: Plugin>(plugin: P) -> io::Result<()> {
    let (out, mut outgoing) = mpsc::unbounded_channel::<Message>();
    let writer = tokio::spawn(async move {
        let mut stdout = tokio::io::stdout();
        while let Some(message) = outgoing.recv().await {
            if write_frame(&mut stdout, &message).await.is_err() {
                break;
            }
        }
    });

    let server = Arc::new(Server { plugin, sessions: Mutex::default(), next_session: AtomicU64::new(1), out });
    let mut calls = listen(&server, BufReader::new(tokio::io::stdin())).await?;
    calls.shutdown().await;
    server.plugin.shutdown().await;
    drop(server);
    writer.abort();
    Ok(())
}

/// Begins what is asked for until there is no more, and answers what still goes on then.
async fn listen<P: Plugin>(server: &Arc<Server<P>>, mut reader: impl AsyncBufRead + Unpin) -> io::Result<JoinSet<()>> {
    let mut buffer = String::new();
    let mut calls = JoinSet::new();
    let (_, mut last_forecast) = oneshot::channel::<()>();
    while let Some(request) = read_frame::<Request, _>(&mut reader, &mut buffer).await? {
        if request.method == Method::Shutdown {
            break;
        }
        while calls.try_join_next().is_some() {}
        let server = Arc::clone(server);
        // The latest forecast is the one that counts, so each waits for the one before.
        let is_call = request.method == Method::Call;
        let turn = (request.method == Method::Prepare).then(|| {
            let (done, next) = oneshot::channel();
            (mem::replace(&mut last_forecast, next), done)
        });
        // What is asked for first also begins first, as the next may depend on it.
        let (begun, has_begun) = oneshot::channel::<()>();
        calls.spawn(async move {
            let _done;
            if let Some((earlier, done)) = turn {
                let _ = earlier.await;
                _done = done;
            }
            let id = request.id;
            let _guard = Panic { id, out: server.out.clone() };
            let mut work = pin!(phases::of(request.method.phase(), server.handle(request)));
            let mut begun = Some(begun);
            let (outcome, phases) = poll_fn(|context| {
                let outcome = work.as_mut().poll(context);
                begun.take();
                outcome
            })
            .await;
            let (result, error) = match outcome {
                Ok(result) => (Some(result), None),
                Err(error) => (None, Some(error)),
            };
            let _ = server.out.send(Message { id: Some(id), result, error, phases, ..Message::default() });
        });
        if is_call {
            let _ = has_begun.await;
        }
    }
    Ok(calls)
}

impl<P: Plugin> Server<P> {
    async fn handle(&self, request: Request) -> Result<Json> {
        let params = request.params.as_deref();
        match request.method {
            Method::Hello => to_json(&Manifest {
                name: self.plugin.name().to_owned(),
                version: self.plugin.version().to_owned(),
                protocol: PROTOCOL_VERSION,
                kinds: self.plugin.kinds(),
                about: self.plugin.about().to_owned(),
                keeps: self.plugin.keeps(),
                options: self.plugin.options(),
                actions: self.plugin.actions(),
            }),
            Method::Prepare => {
                self.plugin.prepare(from_json(params)?).await?;
                to_json(&())
            }
            Method::Open => {
                let id = self.next_session.fetch_add(1, Ordering::Relaxed);
                let events = Events { session: id, out: self.out.clone() };
                let session = self.plugin.open(params, events).await?;
                self.sessions.lock().unwrap().insert(id, Arc::new(session));
                to_json(&id)
            }
            Method::Call => {
                let session = self.session(request.session)?;
                let action = request.action.ok_or_else(|| PluginError::invalid("a call needs an action"))?;
                let events = Events { session: request.session.unwrap_or_default(), out: self.out.clone() };
                CALLED.scope(events, self.plugin.call(&session, &action, params)).await
            }
            Method::Close => {
                let session = self.session(request.session)?;
                self.sessions.lock().unwrap().remove(&request.session.unwrap_or_default());
                self.plugin.close(&session).await?;
                to_json(&())
            }
            Method::Shutdown | Method::Unknown => to_json(&()),
        }
    }

    fn session(&self, id: Option<SessionId>) -> Result<Arc<P::Session>> {
        let id = id.ok_or_else(|| PluginError::invalid("this method needs a session"))?;
        let session = self.sessions.lock().unwrap().get(&id).cloned();
        session.ok_or_else(|| PluginError::closed(format!("session {id} is closed")))
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use serde_json::json;

    use super::*;

    struct Nothing;

    impl Plugin for Nothing {
        type Session = ();

        fn name(&self) -> &str {
            "nothing"
        }
        fn version(&self) -> &str {
            "1.0.0"
        }
        fn actions(&self) -> Vec<Action> {
            Vec::new()
        }
        async fn open(&self, _: Option<&RawValue>, _: Events) -> Result<()> {
            Ok(())
        }
        async fn call(&self, (): &(), action: &str, _: Option<&RawValue>) -> Result<Json> {
            Err(PluginError::unsupported(action))
        }
        async fn close(&self, (): &()) -> Result<()> {
            Ok(())
        }
    }

    /// Takes longer to get ready for fewer sessions.
    #[derive(Default)]
    struct Slow {
        known: Mutex<Vec<usize>>,
    }

    impl Plugin for Slow {
        type Session = ();

        fn name(&self) -> &str {
            "slow"
        }
        fn version(&self) -> &str {
            "1.0.0"
        }
        fn actions(&self) -> Vec<Action> {
            Vec::new()
        }
        async fn prepare(&self, forecast: Forecast) -> Result<()> {
            tokio::time::sleep(Duration::from_secs(60 / forecast.sessions as u64)).await;
            self.known.lock().unwrap().push(forecast.sessions);
            Ok(())
        }
        async fn open(&self, _: Option<&RawValue>, _: Events) -> Result<()> {
            Ok(())
        }
        async fn call(&self, (): &(), action: &str, _: Option<&RawValue>) -> Result<Json> {
            Err(PluginError::unsupported(action))
        }
        async fn close(&self, (): &()) -> Result<()> {
            Ok(())
        }
    }

    #[tokio::test(start_paused = true)]
    async fn forecasts_are_heard_in_the_order_they_were_made() {
        let mut asked = Vec::new();
        for sessions in [1, 29, 3] {
            let forecast = json!({ "id": sessions, "method": "prepare", "params": { "sessions": sessions, "at_once": 1 } });
            write_frame(&mut asked, &forecast).await.unwrap();
        }
        let (out, _outgoing) = mpsc::unbounded_channel();
        let server = Server { plugin: Slow::default(), sessions: Mutex::default(), next_session: AtomicU64::new(1), out };
        let server = Arc::new(server);
        listen(&server, &asked[..]).await.unwrap().join_all().await;
        assert_eq!(*server.plugin.known.lock().unwrap(), [1, 29, 3]);
    }

    /// Writes down what it is asked for.
    #[derive(Default)]
    struct Noting {
        asked: Mutex<Vec<String>>,
    }

    impl Plugin for Noting {
        type Session = ();

        fn name(&self) -> &str {
            "noting"
        }
        fn version(&self) -> &str {
            "1.0.0"
        }
        fn actions(&self) -> Vec<Action> {
            Vec::new()
        }
        async fn open(&self, _: Option<&RawValue>, _: Events) -> Result<()> {
            Ok(())
        }
        async fn call(&self, (): &(), action: &str, _: Option<&RawValue>) -> Result<Json> {
            self.asked.lock().unwrap().push(action.to_owned());
            to_json(&())
        }
        async fn close(&self, (): &()) -> Result<()> {
            Ok(())
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 8)]
    async fn calls_begin_in_the_order_they_were_made() {
        let expected: Vec<String> = (0..2000).map(|number| number.to_string()).collect();
        let mut asked = Vec::new();
        for (id, action) in expected.iter().enumerate() {
            write_frame(&mut asked, &json!({ "id": id, "method": "call", "session": 1, "action": action })).await.unwrap();
        }
        let (out, _outgoing) = mpsc::unbounded_channel();
        let sessions = Mutex::new(HashMap::from([(1, Arc::new(()))]));
        let server = Arc::new(Server { plugin: Noting::default(), sessions, next_session: AtomicU64::new(2), out });
        listen(&server, &asked[..]).await.unwrap().join_all().await;
        assert_eq!(*server.plugin.asked.lock().unwrap(), expected);
    }

    #[tokio::test]
    async fn a_plugin_works_with_an_everytest_that_came_later() {
        let (out, _outgoing) = mpsc::unbounded_channel();
        let server = Server { plugin: Nothing, sessions: Mutex::default(), next_session: AtomicU64::new(1), out };
        let hello = serde_json::from_str(r#"{"id":1,"method":"hello","params":{"protocol":9,"features":["new"]}}"#).unwrap();
        let manifest: Manifest = from_json(Some(&server.handle(hello).await.unwrap())).unwrap();
        assert_eq!(manifest.protocol, PROTOCOL_VERSION);
        let later = serde_json::from_str(r#"{"id":2,"method":"pause"}"#).unwrap();
        assert_eq!(server.handle(later).await.unwrap().get(), "null");
    }
}
