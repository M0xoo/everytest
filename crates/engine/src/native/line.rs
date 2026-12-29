//! The way from a test to the plugins.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::{Rc, Weak},
    sync::Arc,
};

use everytest_language::Name;
use everytest_protocol::{Json, Method, PluginError, SessionId, to_json};
use tokio::sync::oneshot;

use super::{
    World,
    browser::Context,
    launched::{Browser, Holder},
};
use crate::{
    plugins::Plugins,
    worker::{Call, Outbox, WorkerId},
};

type Answer = Result<Option<Json>, PluginError>;

pub struct Line {
    pub plugins: Arc<Plugins>,
    pub worker: WorkerId,
    /// Where answers and events arrive, for whoever reads them to hand them to [`Line::answer`] and [`Line::tell`].
    pub outbox: Outbox,
    pub next: Cell<u64>,
    pub waiting: RefCell<HashMap<u64, oneshot::Sender<Answer>>>,
    /// The browsers that tests share, by their names.
    pub browsers: RefCell<HashMap<Name, Rc<Browser>>>,
    /// By the plugin and the number that it gave them.
    pub contexts: RefCell<HashMap<(Name, SessionId), Weak<Context>>>,
    /// Who holds a browser that others use too.
    pub holders: RefCell<HashMap<(Name, SessionId), Weak<dyn Holder>>>,
}

impl Line {
    pub async fn request(
        &self,
        plugin: &str,
        method: Method,
        session: Option<SessionId>,
        action: Option<&str>,
        params: &serde_json::Value,
    ) -> Answer {
        let id = self.next.get();
        self.next.set(id + 1);
        let (sender, answer) = oneshot::channel();
        self.waiting.borrow_mut().insert(id, sender);
        let params = Some(to_json(params)?);
        let call = Call { id, plugin: plugin.to_owned(), method, session, action: action.map(Into::into), params };
        self.plugins.call(self.worker, &self.outbox, call, None);
        answer.await.unwrap_or_else(|_| Err(PluginError::closed("the run is over")))
    }

    pub fn answer(&self, id: u64, answer: Answer) {
        if let Some(waiting) = self.waiting.borrow_mut().remove(&id) {
            // Nobody waits any more after a timeout.
            let _ = waiting.send(answer);
        }
    }

    pub fn tell(&self, world: &Rc<World>, plugin: &str, session: SessionId, event: &str, data: Option<&Json>) {
        let teller = (plugin.into(), session);
        let context = self.contexts.borrow().get(&teller).and_then(Weak::upgrade);
        if let Some(context) = context {
            context.hear(world, event, data);
        }
        let holder = self.holders.borrow().get(&teller).and_then(Weak::upgrade);
        if let Some(holder) = holder.filter(|_| event == "browser_gone") {
            holder.lose(world);
        }
    }
}
