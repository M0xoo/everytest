//! The way from a test to the plugins.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::{Rc, Weak},
    sync::Arc,
    time::Duration,
};

use everytest_language::Name;
use everytest_protocol::{Json, Method, Phase, PluginError, SessionId, to_json};
use tokio::{sync::oneshot, time::Instant};

use super::{
    World,
    browser::Context,
    launched::{Browser, Holder},
    steps,
};
use crate::{
    output::Console,
    plugins::Plugins,
    run::Busy,
    worker::{Call, Doing, Outbox, Work, WorkerId},
};

type Answer = Result<Option<Json>, PluginError>;
/// Who waits for an answer, and for what its time went on.
type Waiting = oneshot::Sender<(Answer, Vec<Phase>)>;

pub struct Line {
    pub plugins: Arc<Plugins>,
    pub worker: WorkerId,
    pub console: Console,
    pub work: Work,
    /// Where answers and events arrive, for whoever reads them to hand them to [`Line::answer`] and [`Line::tell`].
    pub outbox: Outbox,
    pub next: Cell<u64>,
    pub waiting: RefCell<HashMap<u64, Waiting>>,
    /// The browsers that tests share, by their names.
    pub browsers: RefCell<HashMap<Name, Rc<Browser>>>,
    /// By the plugin and the number that it gave them.
    pub contexts: RefCell<HashMap<(Name, SessionId), Weak<Context>>>,
    /// Who holds a browser that others use too.
    pub holders: RefCell<HashMap<(Name, SessionId), Weak<dyn Holder>>>,
}

impl Line {
    /// Says what the worker does from now on, and how long that may take. The engine looks at it once a second: a message
    /// would wake it several times in each test.
    pub fn doing(&self, what: String, left: Option<Duration>) {
        let left = left.map(|left| left.as_millis() as u64);
        *self.work.lock().unwrap() = Busy::of(&Doing { what, left });
    }

    pub async fn request(
        &self,
        world: &World,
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
        let began = Instant::now();
        self.plugins.call(self.worker, &self.outbox, call, &self.console);
        let Ok((answer, phases)) = answer.await else { return Err(PluginError::closed("the run is over")) };
        steps::note_answer(world, method, began, phases);
        answer
    }

    pub fn answer(&self, id: u64, answer: Answer, phases: Vec<Phase>) {
        if let Some(waiting) = self.waiting.borrow_mut().remove(&id) {
            // Nobody waits any more after a timeout.
            let _ = waiting.send((answer, phases));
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
