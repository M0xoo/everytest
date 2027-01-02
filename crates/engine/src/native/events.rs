//! What pages tell a test without being asked: listeners, waits, and the things that are told.

use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
    task::{Context, Waker},
};

use everytest_language::Name;
use everytest_protocol::phase;
use serde_json::{Value as Json, json};
use tokio::{sync::mpsc, time::timeout};

use super::{
    World, bridge,
    browser::{Page, params},
    builtins,
    handles::JsHandle,
    interpret::{call_and_wait, call_on_and_wait},
    journal::perform,
    steps::{RunningTest, record, spawn, spend},
    value::{Flow, Host, Local, Stop, Value},
    workers::Worker,
};

/// What has to be watched for an event to be told, if anything.
pub fn topic_of(event: &str) -> Flow<Option<&'static str>> {
    Ok(Some(match event {
        "request" | "response" | "requestfinished" | "requestfailed" => "network",
        "console" | "pageerror" => "console",
        "dialog" | "dialogclosed" => "dialog",
        "filechooser" => "filechooser",
        "websocket" => "sockets",
        "domcontentloaded" | "load" | "pageload" => "lifecycle",
        "weberror" => "console",
        "close" | "crash" | "pageclose" | "download" | "frameattached" | "framedetached" | "framenavigated" | "page"
        | "popup" | "serviceworker" | "worker" => return Ok(None),
        _ => return Err(Stop::gap(format_args!("the event \"{event}\""))),
    }))
}

/// The test a function was handed over by, which its errors belong to.
#[derive(Clone)]
pub struct Blame(Option<Weak<RunningTest>>);

impl Blame {
    pub fn now(world: &World) -> Self {
        Self(world.test().map(|test| Rc::downgrade(&test)))
    }

    pub fn take(&self, outcome: Flow<()>) {
        if let (Err(stop), Some(test)) = (outcome, self.0.as_ref().and_then(Weak::upgrade)) {
            test.give_up(stop);
        }
    }
}

#[derive(Clone)]
enum Purpose {
    /// `on` and `once`, with what `function` is called on.
    Tell { function: Value, this: Option<Weak<dyn Host>>, is_once: bool, blame: Blame },
    /// `waitForEvent`: the first event that `accepts` takes is sent on.
    Await { accepts: Accepts, found: mpsc::UnboundedSender<Flow<Value>> },
}

/// Whether an event is the one a test waits for.
pub type Accepts = Rc<dyn Fn(Rc<World>, Value) -> Local<Flow<bool>>>;

#[derive(Clone)]
struct Listener {
    id: u64,
    event: Name,
    purpose: Purpose,
}

/// Runs `work` as far as it gets right now: a listener may add others, for what is told next.
fn begin(work: impl Future<Output = ()> + 'static) {
    let mut work = Box::pin(tokio::task::unconstrained(work));
    if work.as_mut().poll(&mut Context::from_waker(Waker::noop())).is_pending() {
        spawn(work);
    }
}

#[derive(Default)]
pub struct Listeners {
    list: RefCell<Vec<Listener>>,
    next: Cell<u64>,
}

/// Forgets a listener when the wait is over, or given up.
struct Waiting<'l>(&'l Listeners, u64);

impl Drop for Waiting<'_> {
    fn drop(&mut self) {
        self.0.list.borrow_mut().retain(|listener| listener.id != self.1);
    }
}

impl Listeners {
    fn add(&self, event: &str, purpose: Purpose) -> u64 {
        let id = self.next.get();
        self.next.set(id + 1);
        self.list.borrow_mut().push(Listener { id, event: event.into(), purpose });
        id
    }

    /// Nothing waited for can come any more, except what `event` just told.
    pub fn end_waits(&self, event: &str, stop: &Stop) {
        for Listener { purpose, .. } in self.list.borrow().iter().filter(|listener| &*listener.event != event) {
            if let Purpose::Await { found, .. } = purpose {
                let (found, stop) = (found.clone(), stop.clone());
                // After what was told before this.
                spawn(async move { drop(found.send(Err(stop))) });
            }
        }
    }

    /// Has `function` told, like `on` does.
    pub fn tell(&self, world: &World, event: &str, function: Value) {
        self.add(event, Purpose::Tell { function, this: None, is_once: false, blame: Blame::now(world) });
    }

    fn remove(&self, event: &str, function: &Value) {
        let mut list = self.list.borrow_mut();
        let is_it = |listener: &Listener| {
            &*listener.event == event
                && matches!(&listener.purpose, Purpose::Tell { function: known, .. } if known.is_identical(function))
        };
        if let Some(at) = list.iter().rposition(is_it) {
            list.remove(at);
        }
    }

    fn remove_all(&self, event: Option<&Name>) {
        let is_other = |listener: &Listener| event.is_some_and(|event| *event != listener.event);
        self.list.borrow_mut().retain(|listener| matches!(listener.purpose, Purpose::Await { .. }) || is_other(listener));
    }

    /// Tells whoever listens; answers whether anyone did.
    pub fn emit(&self, world: &Rc<World>, event: &str, value: &Value) -> bool {
        let told: Vec<_> = self.list.borrow().iter().filter(|listener| &*listener.event == event).cloned().collect();
        self.list
            .borrow_mut()
            .retain(|listener| &*listener.event != event || !matches!(listener.purpose, Purpose::Tell { is_once: true, .. }));
        let is_heard = !told.is_empty();
        for Listener { purpose, .. } in told {
            let (world, value) = (Rc::clone(world), value.clone());
            begin(async move {
                match purpose {
                    Purpose::Tell { function, this, blame, .. } => {
                        let this = this.and_then(|this| this.upgrade()).map(Value::Host);
                        let told = async {
                            bridge::sync(&world).await?;
                            call_on_and_wait(&world, &function, this, vec![value]).await
                        };
                        blame.take(told.await.map(drop));
                    }
                    Purpose::Await { accepts, found } => {
                        let answer = match accepts(world, value.clone()).await {
                            Ok(true) => Ok(value),
                            Ok(false) => return,
                            Err(stop) => Err(stop),
                        };
                        // The wait may be over by now.
                        let _ = found.send(answer);
                    }
                }
            });
        }
        is_heard
    }

    pub async fn next(&self, event: &str, accepts: Accepts, limit: u64, what: &str) -> Flow<Value> {
        let (found, mut finds) = mpsc::unbounded_channel();
        let _waiting = Waiting(self, self.add(event, Purpose::Await { accepts, found }));
        match timeout(std::time::Duration::from_millis(limit), finds.recv()).await {
            Ok(found) => found.unwrap_or_else(|| Err(Stop::error("nothing more to wait for"))),
            Err(_) => Err(Stop::named("TimeoutError", format!("no {what} within {limit}ms"))),
        }
    }
}

/// Something that tells about events: a page or a context.
pub trait Emitter: Host + Sized {
    fn listeners(&self) -> &Listeners;
    /// Has the events told from now on. What the test does next waits until they are.
    fn expect(self: &Rc<Self>, world: &Rc<World>, event: &str) -> Flow<()>;
    /// Notes that the test asks for this event itself, so that it fails if the browser cannot tell of it.
    fn need(&self, _event: &str) {}
    fn patience(&self) -> Option<f64>;
}

/// A step of the test; a later attempt gets the same answer again.
pub async fn wait_for<E: Emitter>(
    emitter: &Rc<E>,
    world: &Rc<World>,
    title: &str,
    event: &str,
    accepts: Accepts,
    limit: Option<f64>,
    what: &str,
) -> Flow<Value> {
    emitter.need(event);
    emitter.expect(world, event)?;
    let title = format!("{}.{title}", emitter.kind());
    let next = async {
        let next = emitter.listeners().next(event, accepts, world.time_left(limit.or(emitter.patience())), what);
        let kind = match event {
            "request" | "requestfinished" | "requestfailed" | "response" => phase::REQUEST,
            _ => phase::CONDITION,
        };
        let next = spend(world, kind, None, next);
        next.await.map_err(|stop| stop.reword(|message| format!("{title}: {message}")))
    };
    let next = async {
        let answer = perform(world, || title.clone(), false, None, next).await;
        answer.unwrap_or_else(|_| Err(Stop::error("the test changed before the step it stopped at")))
    };
    record(world, || title.clone(), "call", next).await
}

/// The methods about events; nothing if `method` is not one of them.
pub async fn call<E: Emitter>(emitter: &Rc<E>, world: &Rc<World>, method: &str, arguments: &[Value]) -> Option<Flow<Value>> {
    if !METHODS.contains(&method) {
        return None;
    }
    let argument = |at: usize| arguments.get(at).cloned().unwrap_or_default();
    let (first, second) = (argument(0), argument(1));
    let this = || Ok(Value::Host(Rc::clone(emitter) as Rc<dyn Host>));
    let Some(event) = first.as_text() else {
        if method == "removeAllListeners" {
            emitter.listeners().remove_all(None);
            return Some(this());
        }
        return Some(Err(Stop::type_error("expected the name of an event")));
    };
    Some(match method {
        "on" | "addListener" | "once" | "prependListener" => {
            emitter.need(event);
            if let Err(stop) = emitter.expect(world, event) {
                return Some(Err(stop));
            }
            // Whatever a listener remembers would be missing when the test goes on without its first steps.
            world.cannot_repeat();
            let called_on = Rc::downgrade(emitter) as Weak<dyn Host>;
            let (is_once, blame) = (method == "once", Blame::now(world));
            let purpose = Purpose::Tell { function: second, this: Some(called_on), is_once, blame };
            emitter.listeners().add(event, purpose);
            if method == "prependListener" {
                emitter.listeners().list.borrow_mut().rotate_right(1);
            }
            this()
        }
        "off" | "removeListener" => {
            emitter.listeners().remove(event, &second);
            this()
        }
        "removeAllListeners" => {
            emitter.listeners().remove_all(Some(event));
            this()
        }
        _ => {
            let (predicate, limit) = if second.is_function() {
                (second, None)
            } else {
                (second.field("predicate"), second.field("timeout").as_number())
            };
            let title = format!("waitForEvent('{event}')");
            wait_for(emitter, world, &title, event, by_function(predicate), limit, &format!("\"{event}\" event")).await
        }
    })
}

const METHODS: &[&str] =
    &["addListener", "off", "on", "once", "prependListener", "removeAllListeners", "removeListener", "waitForEvent"];

/// Accepts what a function of the test says yes to; anything without one.
pub fn by_function(function: Value) -> Accepts {
    Rc::new(move |world, value| {
        let function = function.clone();
        Box::pin(async move { Ok(function.is_nothing() || call_and_wait(&world, &function, vec![value]).await?.is_true()) })
    })
}

// --- what is told ---

fn text(json: &Json, name: &str) -> Value {
    json[name].as_str().unwrap_or_default().into()
}

/// A value as a preview of an object says it.
fn plain(value: &Json) -> String {
    value.as_str().map_or_else(|| value.to_string(), ToOwned::to_owned)
}

/// A list from the preview of its members, which says nothing of the empty ones.
fn list_of(members: &Json) -> String {
    let members = members.as_array().into_iter().flatten();
    let mut members: Vec<(usize, String)> =
        members.filter_map(|member| Some((plain(&member["name"]).parse().ok()?, plain(&member["value"])))).collect();
    members.sort_unstable();
    let (mut shown, mut next) = (Vec::new(), 0);
    for (index, value) in members {
        match index - next {
            0 => {}
            1 => shown.push("empty".to_owned()),
            missing => shown.push(format!("empty x {missing}")),
        }
        shown.push(value);
        next = index + 1;
    }
    format!("[{}]", shown.join(", "))
}

pub struct ConsoleMessage {
    pub page: Weak<Page>,
    /// The worker that wrote it, if one did.
    pub worker: Option<Rc<Worker>>,
    pub sent: Json,
}

pub fn page_value(page: &Weak<Page>) -> Value {
    page.upgrade().map_or(Value::Null, |page| Value::Host(page))
}

impl ConsoleMessage {
    fn shown(&self) -> String {
        let shown = |argument: &Json| match argument {
            Json::Object(fields) if fields.get("type").is_some_and(|kind| kind == "string") => text(argument, "value").to_text(),
            _ => {
                let preview = &argument["preview"]["properties"];
                if argument["description"] == "Object" && preview.is_array() {
                    let members = preview.as_array().into_iter().flatten();
                    let members = members.map(|member| format!("{}: {}", plain(&member["name"]), plain(&member["value"])));
                    return format!("{{{}}}", members.collect::<Vec<_>>().join(", "));
                }
                if argument["subtype"] == "node" {
                    return "JSHandle@node".to_owned();
                }
                if argument["subtype"] == "array" && preview.is_array() {
                    return list_of(preview);
                }
                match argument["unserializableValue"].as_str() {
                    Some("-0") => return "0".to_owned(),
                    Some(big) if big.ends_with('n') => return "undefined".to_owned(),
                    _ => {}
                }
                let described = ["unserializableValue", "description"].iter().find_map(|name| argument[*name].as_str());
                described
                    .map_or_else(|| argument.get("value").map_or(Value::Undefined, Value::from_json).to_text(), ToOwned::to_owned)
            }
        };
        self.sent["args"].as_array().into_iter().flatten().map(shown).collect::<Vec<_>>().join(" ")
    }

    fn location(&self) -> Json {
        let place = &self.sent["stackTrace"]["callFrames"][0];
        let number = |name: &str| place[name].as_u64().unwrap_or(0);
        json!({
            "url": place["url"].as_str().unwrap_or_default(),
            "lineNumber": number("lineNumber"),
            "columnNumber": number("columnNumber"),
        })
    }

    fn is_of_service(&self) -> bool {
        self.worker.as_ref().is_some_and(|worker| worker.is_service())
    }

    /// Its type, its text and where it comes from.
    pub fn describe(&self) -> (String, String, Json) {
        (text(&self.sent, "type").to_text(), self.shown(), self.location())
    }
}

impl Host for ConsoleMessage {
    fn kind(&self) -> &'static str {
        "consoleMessage"
    }

    fn call(self: Rc<Self>, world: Rc<World>, method: Name, _: Vec<Value>) -> Local<Flow<Value>> {
        let outcome = match &*method {
            "type" => Ok(text(&self.sent, "type")),
            "text" => Ok(self.shown().into()),
            "location" => Ok(Value::from_json(&self.location())),
            "page" => Ok(if self.is_of_service() { Value::Null } else { page_value(&self.page) }),
            "worker" => Ok(self.worker.clone().map_or(Value::Null, |worker| Value::Host(worker))),
            "args" => self.page.upgrade().map_or_else(
                || Ok(Value::list([])),
                |page| {
                    let sent = self.sent["args"].as_array().into_iter().flatten();
                    let held =
                        sent.map(|sent| Ok(Value::Host(JsHandle::told(&world, &page, self.sent["frame"].as_str(), sent)?)));
                    Ok(Value::list(held.collect::<Flow<Vec<_>>>()?))
                },
            ),
            _ => Err(Stop::gap(format_args!("consoleMessage.{method}()"))),
        };
        Box::pin(std::future::ready(outcome))
    }
}

pub struct Dialog {
    pub page: Weak<Page>,
    pub sent: Json,
}

impl Dialog {
    pub async fn answer(&self, world: &World, accept: bool, text: &Value) -> Flow<()> {
        let Some(page) = self.page.upgrade() else { return Ok(()) };
        let answer = json!({ "accept": accept, "text": text.as_text().map(|text| text.to_string()) });
        page.tell_plugin(world, "answer_dialog", answer).await.map(drop)
    }
}

impl Host for Dialog {
    fn kind(&self) -> &'static str {
        "dialog"
    }

    fn call(self: Rc<Self>, world: Rc<World>, method: Name, arguments: Vec<Value>) -> Local<Flow<Value>> {
        Box::pin(async move {
            Ok(match &*method {
                "type" => text(&self.sent, "type"),
                "message" => text(&self.sent, "message"),
                "defaultValue" => text(&self.sent, "defaultPrompt"),
                "page" => page_value(&self.page),
                "accept" | "dismiss" => {
                    let text = arguments.into_iter().next().unwrap_or_default();
                    self.answer(&world, &*method == "accept", &text).await?;
                    Value::Undefined
                }
                _ => return Err(Stop::gap(format_args!("dialog.{method}()"))),
            })
        })
    }
}

pub struct FileChooser {
    pub page: Weak<Page>,
    pub sent: Json,
}

impl Host for FileChooser {
    fn kind(&self) -> &'static str {
        "fileChooser"
    }

    fn takes_time(&self, method: &str) -> bool {
        method == "setFiles"
    }

    fn call(self: Rc<Self>, world: Rc<World>, method: Name, arguments: Vec<Value>) -> Local<Flow<Value>> {
        Box::pin(async move {
            Ok(match &*method {
                "element" => {
                    let page = self.page.upgrade().ok_or_else(|| Stop::error("fileChooser.element(): the page is closed"))?;
                    let place = json!({ "node": self.sent["backendNodeId"], "frame": self.sent["frameId"] });
                    let element = page.tell_plugin(&world, "node_element", place).await?;
                    Value::Host(JsHandle::read(&world, &page, element.as_ref())?)
                }
                "isMultiple" => (self.sent["mode"] == "selectMultiple").into(),
                "page" => page_value(&self.page),
                "setFiles" => {
                    let page = self.page.upgrade().ok_or_else(|| Stop::error("fileChooser.setFiles(): the page is closed"))?;
                    let place = params([("node", self.sent["backendNodeId"].clone()), ("frame", self.sent["frameId"].clone())]);
                    let limit = arguments.get(1).and_then(|options| options.field("timeout").as_number());
                    let files = arguments.first().cloned().unwrap_or_default();
                    page.set_files(&world, "fileChooser.setFiles()", place, &files, limit).await?;
                    Value::Undefined
                }
                _ => return Err(Stop::gap(format_args!("fileChooser.{method}()"))),
            })
        })
    }
}

/// What a context tells of an error in one of its pages.
pub struct WebError {
    pub page: Weak<Page>,
    pub error: Value,
}

impl Host for WebError {
    fn kind(&self) -> &'static str {
        "webError"
    }

    fn call(self: Rc<Self>, _: Rc<World>, method: Name, _: Vec<Value>) -> Local<Flow<Value>> {
        let outcome = match &*method {
            "error" => Ok(self.error.clone()),
            "page" => Ok(page_value(&self.page)),
            _ => Err(Stop::gap(format_args!("webError.{method}()"))),
        };
        Box::pin(std::future::ready(outcome))
    }
}

/// An error no script of the page caught.
pub fn thrown(sent: &Json) -> Value {
    let details = &sent["exceptionDetails"];
    let exception = &details["exception"];
    let described = match (exception["description"].as_str(), exception.get("value")) {
        (Some(description), _) => description.to_owned(),
        (None, Some(value)) => Value::from_json(value).to_text(),
        (None, None) => {
            let text = details["text"].as_str().unwrap_or_default();
            text.strip_prefix("Uncaught ").unwrap_or(text).to_owned()
        }
    };
    let named = described.split_once(": ").filter(|(name, _)| {
        name.ends_with("Error") && name.chars().all(|character| character.is_alphanumeric() || character == '_')
    });
    let Some((name, rest)) = named else { return builtins::error("Error", &described) };
    // The stack begins on a line of its own.
    let message: Vec<_> = rest.lines().take_while(|line| !line.trim_start().starts_with("at ")).collect();
    builtins::error(name, &message.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_errors_of_the_page() {
        let read = |description: &str| {
            let error =
                thrown(&json!({ "exceptionDetails": { "text": "Uncaught", "exception": { "description": description } } }));
            let Value::Error(error) = error else { panic!() };
            (error.name.to_string(), error.message.clone())
        };
        assert_eq!(read("TypeError: a is\nnot b\n    at http://x/:1:2"), ("TypeError".into(), "a is\nnot b".into()));
        assert_eq!(read("just text: more"), ("Error".into(), "just text: more".into()));
    }
}
