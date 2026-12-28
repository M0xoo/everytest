//! What pages tell a test without being asked: listeners, waits, and the things that are told.

use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
};

use everytest_language::Name;
use serde_json::{Value as Json, json};
use tokio::{sync::mpsc, time::timeout};

use super::{
    World,
    browser::{Page, params},
    builtins,
    interpret::call_and_wait,
    journal::perform,
    steps::{RunningTest, record, spawn},
    value::{Flow, Host, Local, Stop, Value},
};

/// What has to be watched for an event to be told, if anything.
pub fn topic_of(event: &str) -> Flow<Option<&'static str>> {
    Ok(Some(match event {
        "request" | "response" | "requestfinished" | "requestfailed" => "network",
        "console" | "pageerror" => "console",
        "dialog" => "dialog",
        "filechooser" => "filechooser",
        "close" | "frameattached" | "framedetached" | "framenavigated" => return Ok(None),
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
    /// `on` and `once`.
    Tell { function: Value, is_once: bool, blame: Blame },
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
            spawn(async move {
                match purpose {
                    Purpose::Tell { function, blame, .. } => {
                        blame.take(call_and_wait(&world, &function, vec![value]).await.map(drop));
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

    async fn next(&self, event: &str, accepts: Accepts, limit: u64, what: &str) -> Flow<Value> {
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
    emitter.expect(world, event)?;
    let title = format!("{}.{title}", emitter.kind());
    let next = async {
        let next = emitter.listeners().next(event, accepts, world.time_left(limit.or(emitter.patience())), what);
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
        "on" | "addListener" | "once" => {
            if let Err(stop) = emitter.expect(world, event) {
                return Some(Err(stop));
            }
            // Whatever a listener remembers would be missing when the test goes on without its first steps.
            world.cannot_repeat();
            let purpose = Purpose::Tell { function: second, is_once: method == "once", blame: Blame::now(world) };
            emitter.listeners().add(event, purpose);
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

const METHODS: &[&str] = &["addListener", "off", "on", "once", "removeAllListeners", "removeListener", "waitForEvent"];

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

pub struct ConsoleMessage {
    pub page: Weak<Page>,
    pub sent: Json,
}

fn page_value(page: &Weak<Page>) -> Value {
    page.upgrade().map_or(Value::Null, |page| Value::Host(page))
}

impl Host for ConsoleMessage {
    fn kind(&self) -> &'static str {
        "consoleMessage"
    }

    fn call(self: Rc<Self>, _: Rc<World>, method: Name, _: Vec<Value>) -> Local<Flow<Value>> {
        let shown = |argument: &Json| match argument {
            Json::Object(fields) if fields.get("type").is_some_and(|kind| kind == "string") => text(argument, "value").to_text(),
            _ => {
                let described = ["unserializableValue", "description"].iter().find_map(|name| argument[*name].as_str());
                described
                    .map_or_else(|| argument.get("value").map_or(Value::Undefined, Value::from_json).to_text(), ToOwned::to_owned)
            }
        };
        let outcome = match &*method {
            "type" => Ok(text(&self.sent, "type")),
            "text" => {
                let shown: Vec<_> = self.sent["args"].as_array().into_iter().flatten().map(shown).collect();
                Ok(shown.join(" ").into())
            }
            "location" => {
                let place = &self.sent["stackTrace"]["callFrames"][0];
                let number = |name: &str| place[name].as_u64().unwrap_or(0);
                Ok(Value::from_json(&json!({
                    "url": place["url"].as_str().unwrap_or_default(),
                    "lineNumber": number("lineNumber"),
                    "columnNumber": number("columnNumber"),
                })))
            }
            "page" => Ok(page_value(&self.page)),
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

    fn call(self: Rc<Self>, world: Rc<World>, method: Name, arguments: Vec<Value>) -> Local<Flow<Value>> {
        Box::pin(async move {
            Ok(match &*method {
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

/// An error no script of the page caught.
pub fn thrown(sent: &Json) -> Value {
    let details = &sent["exceptionDetails"];
    let exception = &details["exception"];
    let described = match (exception["description"].as_str(), exception.get("value")) {
        (Some(description), _) => description.to_owned(),
        (None, Some(value)) => Value::from_json(value).to_text(),
        (None, None) => details["text"].as_str().unwrap_or_default().to_owned(),
    };
    let named = described.split_once(": ").filter(|(name, _)| {
        name.ends_with("Error") && name.chars().all(|character| character.is_alphanumeric() || character == '_')
    });
    let Some((name, rest)) = named else { return builtins::error("Error", &described) };
    // The stack begins on a line of its own.
    let message: Vec<_> = rest.lines().take_while(|line| !line.trim_start().starts_with("at ")).collect();
    builtins::error(name, &message.join("\n"))
}

/// What `waitForFunction` answers: a value of the page that was already fetched.
pub struct Handle(pub Value);

impl Host for Handle {
    fn kind(&self) -> &'static str {
        "jsHandle"
    }

    fn describe(&self) -> String {
        self.0.to_text()
    }

    fn call(self: Rc<Self>, _: Rc<World>, method: Name, _: Vec<Value>) -> Local<Flow<Value>> {
        let outcome = match &*method {
            "jsonValue" => Ok(self.0.clone()),
            "dispose" => Ok(Value::Undefined),
            _ => Err(Stop::gap(format_args!("jsHandle.{method}()"))),
        };
        Box::pin(std::future::ready(outcome))
    }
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
