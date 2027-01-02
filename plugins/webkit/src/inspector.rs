//! A connection to the inspector of one page. WebKit may give a page another process when it goes to another site, which
//! is then a target of its own; whoever uses this one need not know.

use std::{
    collections::HashMap,
    mem,
    pin::Pin,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    task::{Context, Poll},
};

use everytest_plugin_sdk::{Json, PluginError, Result, from_json};
use everytest_web::socket::{self, Near};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json, value::RawValue};
use tokio::sync::{mpsc, oneshot, watch};

const GONE: &str = "the document is gone";

type Reply = Result<Json>;

/// The reply to a command that is already on its way.
pub enum Pending {
    Sent(oneshot::Receiver<Reply>),
    Failed(PluginError),
}

impl Future for Pending {
    type Output = Reply;

    fn poll(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Reply> {
        match self.get_mut() {
            Self::Sent(receiver) => Pin::new(receiver).poll(context).map(|reply| reply.unwrap_or_else(|_| Err(disconnected()))),
            Self::Failed(error) => Poll::Ready(Err(error.clone())),
        }
    }
}

pub enum Heard<'a> {
    /// What the page in the process `target` tells.
    /// `is_early` while that process does not show the page yet.
    Event {
        target: &'a str,
        is_early: bool,
        method: &'a str,
        params: &'a RawValue,
    },
    /// The page is in another process from here on, and all that was in the one before is gone.
    Moved,
    Closed,
}

type Listener = Box<dyn Fn(Heard<'_>) + Send + Sync>;

/// A command that every process of the page is to get.
struct Lasting {
    method: &'static str,
    params: Value,
}

#[derive(Default)]
struct Routes {
    is_closed: bool,
    target: String,
    replies: HashMap<u64, (String, oneshot::Sender<Reply>)>,
    lasting: Vec<Lasting>,
    /// What processes told that do not show the page yet.
    early: HashMap<String, Vec<String>>,
}

pub struct Inspector {
    writer: mpsc::UnboundedSender<Vec<u8>>,
    routes: Mutex<Routes>,
    next_id: AtomicU64,
    is_ready: watch::Sender<bool>,
    hear: Listener,
}

#[derive(Deserialize)]
struct Incoming<'a> {
    id: Option<u64>,
    method: Option<&'a str>,
    #[serde(borrow)]
    params: Option<&'a RawValue>,
    #[serde(borrow)]
    result: Option<&'a RawValue>,
    error: Option<Failure>,
}

#[derive(Deserialize)]
struct Failure {
    message: String,
}

impl Inspector {
    /// Joins the page that the host at `place` shows at `path`.
    pub async fn open(place: &str, path: &str, hear: Listener) -> Result<Arc<Self>> {
        let opened = Near::open(place, path).await.map_err(PluginError::internal)?;
        let socket = opened.map_err(|answer| PluginError::internal(format!("the inspector of WebKit answered {answer}")))?;
        let (writer, outgoing) = mpsc::unbounded_channel();
        let inspector = Arc::new(Self {
            writer,
            routes: Mutex::default(),
            next_id: AtomicU64::new(1),
            is_ready: watch::Sender::new(false),
            hear,
        });
        let listening = Arc::downgrade(&inspector);
        socket::carry(socket, outgoing, move |message| {
            let Some(inspector) = listening.upgrade() else { return };
            match message {
                Some(message) => inspector.take_in(message),
                None => inspector.end(),
            }
        });
        inspector.say("Target.setPauseOnStart", json!({ "pauseOnStart": true }), 0);
        let mut ready = inspector.is_ready.subscribe();
        ready.wait_for(|is_ready| *is_ready).await.map_err(|_| disconnected())?;
        if inspector.routes.lock().unwrap().is_closed { Err(disconnected()) } else { Ok(inspector) }
    }

    pub fn hang_up(&self) {
        // Nothing to say is how whoever writes knows that it is over.
        let _ = self.writer.send(Vec::new());
    }

    fn end(&self) {
        let replies = {
            let mut routes = self.routes.lock().unwrap();
            routes.is_closed = true;
            mem::take(&mut routes.replies)
        };
        drop(replies);
        self.is_ready.send_replace(true);
        (self.hear)(Heard::Closed);
    }

    fn take_in(&self, message: &[u8]) {
        crate::trace("<i", &String::from_utf8_lossy(message));
        let Ok(Incoming { id, method, params, error, .. }) = serde_json::from_slice(message) else { return };
        if let (Some(id), Some(error)) = (id, error) {
            // The process was gone before the command came.
            return self.reply(id, Err(failure(&error.message)));
        }
        let (Some(method), Some(params)) = (method, params) else { return };
        match method {
            "Target.targetCreated" => self.meet(params),
            "Target.didCommitProvisionalTarget" => self.move_to(params),
            "Target.targetDestroyed" => {
                #[derive(Deserialize)]
                #[serde(rename_all = "camelCase")]
                struct Destroyed {
                    target_id: String,
                }
                if let Ok(Destroyed { target_id }) = serde_json::from_str(params.get()) {
                    self.routes.lock().unwrap().early.remove(&target_id);
                    self.forget(&target_id);
                }
            }
            "Target.dispatchMessageFromTarget" => {
                #[derive(Deserialize)]
                #[serde(rename_all = "camelCase")]
                struct Dispatched {
                    target_id: String,
                    message: String,
                }
                if let Ok(Dispatched { target_id, message }) = serde_json::from_str(params.get()) {
                    self.take_from(&target_id, message);
                }
            }
            _ => {}
        }
    }

    fn take_from(&self, target: &str, message: String) {
        let Ok(Incoming { id, method, params, result, error }) = serde_json::from_str(&message) else { return };
        if let Some(id) = id {
            let result = result.unwrap_or(RawValue::NULL).to_owned();
            return self.reply(id, error.map_or(Ok(result), |error| Err(failure(&error.message))));
        }
        let Some(method) = method else { return };
        // What a process asks of the network brings the page there, so it cannot wait until it is.
        let is_early = {
            let mut routes = self.routes.lock().unwrap();
            let early = routes.early.get_mut(target);
            if let Some(early) = early {
                if !method.starts_with("Network.") {
                    return early.push(message);
                }
                true
            } else {
                false
            }
        };
        (self.hear)(Heard::Event { target, is_early, method, params: params.unwrap_or(RawValue::NULL) });
    }

    /// A process for the page, be it the first or one that it may move to.
    fn meet(&self, params: &RawValue) {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Created {
            target_info: Info,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Info {
            target_id: String,
            r#type: String,
            #[serde(default)]
            is_provisional: bool,
            #[serde(default)]
            is_paused: bool,
        }
        let Ok(Created { target_info: Info { target_id, r#type, is_provisional, is_paused } }) =
            serde_json::from_str(params.get())
        else {
            return;
        };
        // Frames and workers are targets as well, in no order.
        let is_page = r#type == "page";
        if is_page {
            let mut routes = self.routes.lock().unwrap();
            for Lasting { method, params } in &routes.lasting {
                self.dispatch(&target_id, method, params, self.number());
            }
            if is_provisional {
                routes.early.insert(target_id.clone(), Vec::new());
            } else {
                routes.target.clone_from(&target_id);
            }
        }
        if is_paused {
            self.say("Target.resume", json!({ "targetId": target_id }), self.number());
        }
        if is_page && !is_provisional {
            self.is_ready.send_replace(true);
        }
    }

    fn move_to(&self, params: &RawValue) {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Committed {
            old_target_id: String,
            new_target_id: String,
        }
        let Ok(Committed { old_target_id, new_target_id }) = serde_json::from_str(params.get()) else { return };
        let early = {
            let mut routes = self.routes.lock().unwrap();
            routes.target.clone_from(&new_target_id);
            routes.early.remove(&new_target_id).unwrap_or_default()
        };
        (self.hear)(Heard::Moved);
        self.forget(&old_target_id);
        for message in early {
            self.take_from(&new_target_id, message);
        }
    }

    /// Nobody answers any more what a process that is gone was asked.
    fn forget(&self, target: &str) {
        let gone: Vec<_> = self.routes.lock().unwrap().replies.extract_if(|_, (asked, _)| asked == target).collect();
        for (_, (_, reply)) in gone {
            let _ = reply.send(Err(PluginError::internal(GONE)));
        }
    }

    fn reply(&self, id: u64, reply: Reply) {
        let waits = self.routes.lock().unwrap().replies.remove(&id);
        if let Some((_, waits)) = waits {
            let _ = waits.send(reply);
        }
    }

    fn number(&self) -> u64 {
        self.next_id.fetch_add(1, Ordering::Relaxed)
    }

    fn say(&self, method: &str, params: impl Serialize, id: u64) -> bool {
        #[derive(Serialize)]
        struct Outgoing<'a, P> {
            id: u64,
            method: &'a str,
            params: P,
        }
        serde_json::to_vec(&Outgoing { id, method, params }).is_ok_and(|bytes| {
            crate::trace("i>", &String::from_utf8_lossy(&bytes));
            self.writer.send(bytes).is_ok()
        })
    }

    /// The command and its envelope have the same number, as only one of them is answered with what matters.
    fn dispatch(&self, target: &str, method: &str, params: impl Serialize, id: u64) -> bool {
        #[derive(Serialize)]
        struct Inner<'a, P> {
            id: u64,
            method: &'a str,
            params: P,
        }
        serde_json::to_string(&Inner { id, method, params })
            .is_ok_and(|message| self.say("Target.sendMessageToTarget", json!({ "targetId": target, "message": message }), id))
    }

    /// Sends a command now and returns its pending reply, so commands can be sent back to back and awaited together.
    pub fn send(&self, method: &str, params: impl Serialize) -> Pending {
        let routes = self.routes.lock().unwrap();
        let target = routes.target.clone();
        drop(routes);
        self.send_to(&target, method, params)
    }

    /// Like [`Self::send`], to the process that told of what the command is about.
    pub fn send_to(&self, target: &str, method: &str, params: impl Serialize) -> Pending {
        let id = self.number();
        let (sender, receiver) = oneshot::channel();
        let mut routes = self.routes.lock().unwrap();
        if routes.is_closed || !self.dispatch(target, method, params, id) {
            return Pending::Failed(disconnected());
        }
        routes.replies.insert(id, (target.to_owned(), sender));
        Pending::Sent(receiver)
    }

    /// Sends a command that processes to come get as well, in place of the one that `is_same` finds.
    pub fn keep(&self, method: &'static str, params: Value, is_same: impl Fn(&Value) -> bool) -> Pending {
        {
            let mut routes = self.routes.lock().unwrap();
            routes.lasting.retain(|kept| kept.method != method || !is_same(&kept.params));
            routes.lasting.push(Lasting { method, params: params.clone() });
        }
        self.send(method, params)
    }

    pub async fn request<T: DeserializeOwned>(&self, method: &str, params: impl Serialize) -> Result<T> {
        from_json(Some(&*self.send(method, params).await?))
    }
}

/// Whether an error says that the document or the page it was about is gone.
pub fn is_gone(error: &PluginError) -> bool {
    [GONE, "Missing injected script", "Could not find InjectedScript"].iter().any(|gone| error.message.starts_with(gone))
}

fn failure(message: &str) -> PluginError {
    PluginError::internal(message)
}

fn disconnected() -> PluginError {
    PluginError::closed("the page is closed")
}
