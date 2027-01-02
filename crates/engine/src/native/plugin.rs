//! Fixtures that plugins provide. A plugin says what it can do, and that becomes what a test can call.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
    time::{Duration, SystemTime},
};

use everytest_language::Name;
use everytest_protocol::{
    Action, ActionKind, END_FILM, FILM, Hello, Json, Lost, Manifest, Method, PROTOCOL_VERSION, PluginError, SCREENSHOT, Selected,
    SessionId, Setup, Shot, TYPING, Typed, Usage, VIEW, agent, is_internal, mask::HIDDEN,
};
use serde_json::json;
use tokio::time::Instant;

use super::{
    World, artifacts,
    browser::{diverged, failed, parsed},
    journal::perform,
    steps::{Typing, record_typing},
    value::{Fields, Flow, Host, Local, Stop, Value},
};
use crate::{event::Shown, keeper, plugins, secrets::without_passwords, worker::SubjectView};

/// The plugins a worker has met.
#[derive(Default)]
pub struct Manifests(RefCell<HashMap<Name, Rc<Manifest>>>);

impl Manifests {
    async fn get(&self, world: &World, name: &Name) -> Flow<Rc<Manifest>> {
        if let Some(known) = self.0.borrow().get(name) {
            return Ok(Rc::clone(known));
        }
        let hello = json!(Hello { protocol: PROTOCOL_VERSION });
        let answer = world.line.request(world, name, Method::Hello, None, None, &hello).await;
        let manifest = answer.and_then(|answer| parsed(answer.as_ref()));
        let manifest: Manifest = manifest.map_err(|error| failed(&format!("starting the {name} plugin"), &error))?;
        let manifest = manifest.understood().map_err(|problem| Stop::error(format!("starting the {name} plugin: {problem}")))?;
        let manifest = Rc::new(manifest);
        self.0.borrow_mut().insert(Arc::clone(name), Rc::clone(&manifest));
        Ok(manifest)
    }
}

/// Whether there is a plugin by this name.
pub fn exists(name: &str) -> bool {
    plugins::exists(name)
}

/// When a file, or the last one in a folder, was written.
fn newest(path: &Path) -> Option<SystemTime> {
    let about = fs::metadata(path).ok()?;
    if !about.is_dir() {
        return about.modified().ok();
    }
    fs::read_dir(path).ok()?.flatten().filter_map(|entry| newest(&entry.path())).max()
}

/// The option that sets up the fixture of a plugin.
pub fn option_of(name: &str) -> Name {
    format!("{name}Options").into()
}

/// The plugin whose fixture `option` sets up.
pub fn with_option(option: &str) -> Option<&str> {
    option.strip_suffix("Options")
}

/// A session of a plugin.
pub struct Connection {
    name: Name,
    session: SessionId,
    manifest: Rc<Manifest>,
    /// The option `app`, and when that was built.
    app: Option<(String, Option<SystemTime>)>,
    /// Sessions the test opened besides the first.
    others: RefCell<Vec<Rc<Connection>>>,
    is_filmed: Cell<bool>,
    pub film_began: Cell<Instant>,
    /// Whether it needs no other picture.
    pub is_pictured: Cell<bool>,
}

/// The method that opens another session of the same plugin.
const NEW_SESSION: &str = "newSession";

impl Connection {
    /// Starts a session for a test, and answers with the fixture.
    pub async fn open(world: &Rc<World>, name: &Name, options: &Value) -> Flow<(Rc<Self>, Value)> {
        let manifest = world.manifests.get(world, name).await?;
        let env = match &world.environment {
            Value::Object(environment) => {
                environment.fields.borrow().iter().map(|(name, value)| (name.to_string(), value.to_text().to_string())).collect()
            }
            _ => HashMap::new(),
        };
        let mut options = options.to_json();
        if let Some(serde_json::Value::Object(given)) = &mut options {
            let accepted = manifest.accepts(given.keys());
            accepted.map_err(|error| failed(&format!("setting up the \"{name}\" fixture"), &error))?;
            let filled = keeper::fill(given, &env, |value| world.console.mask().add(value)).await;
            filled.map_err(|problem| Stop::error(format!("setting up the \"{name}\" fixture: {problem}")))?;
        }
        let app = options.as_ref().and_then(|options| options["app"].as_str());
        let app = app.map(|app| (app.to_owned(), newest(&world.directory.join(app))));
        let options = options.map(|options| everytest_protocol::to_json(&options)).transpose();
        let limit = world.test().map(|test| test.limit()).filter(|limit| !limit.is_zero());
        let setup = json!(Setup {
            directory: world.directory.clone(),
            env,
            options: options.map_err(|error| failed("reading the options", &error))?,
            timeout: limit.map(|limit| u64::try_from(limit.as_millis()).unwrap_or(u64::MAX)),
        });
        // Waiting for a device that others use, or for one to start, says nothing about the test.
        let extend = |by| {
            if let (Some(test), Some(limit)) = (world.test(), limit) {
                test.set_limit(limit + by);
            }
        };
        extend(LONGEST_OPENING);
        let began = Instant::now();
        let opened = world.line.request(world, name, Method::Open, None, None, &setup).await;
        let session = opened.and_then(|session| parsed(session.as_ref()));
        let session = session.map_err(|error| failed(&format!("setting up the \"{name}\" fixture"), &error));
        let connection = session.map(|session| {
            Rc::new(Self {
                name: Arc::clone(name),
                session,
                manifest,
                app,
                others: RefCell::default(),
                is_filmed: Cell::default(),
                film_began: Cell::new(Instant::now()),
                is_pictured: Cell::default(),
            })
        });
        let filmed = match &connection {
            Ok(connection) => artifacts::film_fixture(world, connection).await,
            Err(_) => Ok(()),
        };
        extend(began.elapsed());
        let connection = connection?;
        if let Err(error) = filmed {
            let _ = connection.close(world).await;
            return Err(error);
        }
        if let Some(test) = world.test() {
            test.connections.borrow_mut().push(Rc::clone(&connection));
        }
        let subject =
            Subject { connection: Rc::clone(&connection), target: Vec::new(), lost: Vec::new(), title: name.to_string() };
        Ok((connection, Value::Host(Rc::new(subject))))
    }

    /// The app it was opened with, if that is still the same build.
    pub fn same_app(&self, directory: &Path) -> Option<&str> {
        let (app, built) = self.app.as_ref()?;
        (built.is_some() && newest(&directory.join(app)) == *built).then_some(app)
    }

    pub async fn close(&self, world: &World) -> Flow<()> {
        let mut outcome = Ok(());
        let others: Vec<_> = self.others.borrow_mut().drain(..).collect();
        for connection in others.iter().rev().map(Rc::as_ref).chain([self]) {
            outcome = outcome.and(connection.close_session(world).await);
        }
        outcome
    }

    async fn close_session(&self, world: &World) -> Flow<()> {
        let kept = artifacts::before_close_fixture(world, self).await;
        let closed = world.line.request(world, &self.name, Method::Close, Some(self.session), None, &json!({})).await;
        kept.and(closed.map(drop).map_err(|error| failed(&format!("closing the \"{}\" fixture", self.name), &error)))
    }

    fn action(&self, name: &str) -> Option<&Action> {
        self.manifest.actions.iter().find(|action| action.name == name)
    }

    /// What there is to see, for the report of a failure.
    pub async fn look(&self, world: &World) -> Option<SubjectView> {
        self.action(VIEW)?;
        let view = parsed(self.request(world, VIEW, Vec::new()).await.ok()?.as_ref()).ok()?;
        Some(SubjectView { name: self.name.to_string(), view })
    }

    /// How its screen looks, for those who watch.
    pub async fn glance(&self, world: &World, wants_picture: bool, patience: Duration) -> Option<Shown> {
        let text = self.action("text").filter(|action| action.kind == ActionKind::Read);
        let (action, shown): (_, fn(String) -> Shown) = match text {
            Some(action) => (action, Shown::Text),
            None => (self.action(SCREENSHOT).filter(|_| wants_picture)?, Shown::Picture),
        };
        let usage = json!(Usage { timeout: patience.as_millis() as u64, ..Usage::default() });
        let answer = world.line.request(world, &self.name, Method::Call, Some(self.session), Some(&action.name), &usage).await;
        parsed(answer.ok()?.as_ref()).ok().map(shown)
    }

    async fn request(&self, world: &World, action: &str, args: Vec<serde_json::Value>) -> Result<Option<Json>, PluginError> {
        let usage = Usage { args, ..Usage::default() };
        world.line.request(world, &self.name, Method::Call, Some(self.session), Some(action), &json!(usage)).await
    }

    /// A PNG of it, in base64, if it can be seen.
    pub async fn picture(&self, world: &World) -> Option<String> {
        self.action(SCREENSHOT)?;
        parsed(self.request(world, SCREENSHOT, Vec::new()).await.ok()?.as_ref()).ok()
    }

    /// Begins to film it, if that is possible.
    pub async fn film(&self, world: &World, shot: Shot) -> Flow<()> {
        if self.action(FILM).is_none() {
            return Ok(());
        }
        let begun = self.request(world, FILM, vec![json!(shot)]).await;
        begun.map_err(|error| failed(&format!("filming the \"{}\" fixture", self.name), &error))?;
        self.is_filmed.set(true);
        self.film_began.set(Instant::now());
        Ok(())
    }

    pub fn is_filmed(&self) -> bool {
        self.is_filmed.get()
    }

    /// Ends that, and answers the video that was written to `to`, which lacks an extension.
    pub async fn end_film(&self, world: &World, to: Option<&Path>) -> Flow<Option<PathBuf>> {
        self.is_filmed.set(false);
        let ended = self.request(world, END_FILM, to.map(|to| json!(to)).into_iter().collect()).await;
        let path = ended.and_then(|path| parsed(path.as_ref()));
        path.map_err(|error| failed(&format!("filming the \"{}\" fixture", self.name), &error))
    }

    fn known(&self, wanted: impl Fn(ActionKind) -> bool) -> String {
        let names = self.manifest.actions.iter().filter(|action| wanted(action.kind) && !is_internal(&action.name));
        names.map(|action| action.name.as_str()).collect::<Vec<_>>().join(", ")
    }
}

/// How long a plugin may take to have something ready for a test.
const LONGEST_OPENING: Duration = Duration::from_secs(600);

/// The fixture of a plugin, or the part of it that was selected.
pub struct Subject {
    connection: Rc<Connection>,
    target: Vec<(Name, Vec<serde_json::Value>)>,
    lost: Vec<Lost>,
    title: String,
}

fn to_args(arguments: &[Value]) -> Vec<serde_json::Value> {
    arguments.iter().map(|argument| argument.to_json().unwrap_or_default()).collect()
}

/// What of it has no JSON, which a plugin could not know otherwise.
fn lost(action: &str, arguments: &[Value]) -> Vec<Lost> {
    let lost = arguments.iter().enumerate().flat_map(|(argument, value)| {
        let mut found = Vec::new();
        value.without_json("", &mut found);
        found.into_iter().map(move |(field, value)| Lost { action: action.to_owned(), argument, field, value })
    });
    lost.collect()
}

/// The limit in the last argument, if that has one.
fn own_limit(arguments: &[Value]) -> Option<f64> {
    arguments.last().map(|options| options.field("timeout")).and_then(|limit| limit.as_number())
}

/// The options of a call that a report leaves out, as they can hold secrets and reports get shared.
const PRIVATE: [&str; 2] = ["env", "input"];

fn show_arguments(arguments: &[Value]) -> String {
    let shown = arguments.iter().filter_map(|argument| {
        let Value::Object(object) = argument else { return Some(argument.show()) };
        let fields = object.fields.borrow();
        if !PRIVATE.iter().any(|name| fields.contains_key(*name)) {
            return Some(argument.show());
        }
        let fields = fields.iter().filter(|(name, _)| !PRIVATE.contains(&&***name));
        let fields: Fields = fields.map(|(name, value)| (name.clone(), value.clone())).collect();
        (!fields.is_empty()).then(|| Value::object(fields).show())
    });
    shown.collect::<Vec<_>>().join(", ")
}

impl Subject {
    fn show_call(&self, method: &str, arguments: &[Value]) -> String {
        format!("{}.{method}({})", self.title, show_arguments(arguments))
    }

    async fn ask(
        &self,
        world: &World,
        action: &Action,
        title: impl Fn() -> String,
        not: bool,
        arguments: &[Value],
        limit: Option<f64>,
    ) -> Flow<Value> {
        let target = self.target.iter().map(|(name, args)| Selected { name: name.to_string(), args: args.clone() }).collect();
        let mut usage = Usage { target, args: to_args(arguments), not, timeout: 0, lost: self.lost.clone() };
        usage.lost.extend(lost(&action.name, arguments));
        let connection = &self.connection;
        let key = json!([connection.name.as_ref(), connection.session, action.name, usage]).to_string();
        usage.timeout = world.time_left(own_limit(arguments).or(limit));
        // The task of an agent is the same whoever gives it.
        let is_agent = connection.manifest.kinds.iter().any(|kind| kind == agent::KIND);
        let usage = if is_agent { usage.args.into_iter().next().unwrap_or_default() } else { json!(usage) };
        let is_typing = action.kind == ActionKind::Act && TYPING.contains(&&*action.name);
        let typing = arguments.first().and_then(Value::as_text).filter(|_| is_typing).map(|text| {
            let hidden = [&[Value::from(HIDDEN)], &arguments[1..]].concat();
            Typing::new(world, text, self.show_call(&action.name, &hidden))
        });
        let separator = if action.kind == ActionKind::Expect { " failed\n\n" } else { ": " };
        let work = async {
            if let Some(journal) = &*world.journal.borrow() {
                journal.uses_plugins.set(true);
            }
            let call =
                world.line.request(world, &connection.name, Method::Call, Some(connection.session), Some(&action.name), &usage);
            let reply = perform(world, || key, action.kind != ActionKind::Act, None, call).await;
            let answer: Option<Json> = reply.unwrap_or_else(|_| Err(diverged())).map_err(|error| {
                let name = if error.code == everytest_protocol::ErrorCode::Timeout { "TimeoutError" } else { "Error" };
                Stop::named(name, &*without_passwords(&format!("{}{separator}{}", title(), error.message)))
            })?;
            let answer = answer.as_ref().map(|answer| parsed::<serde_json::Value>(Some(answer))).transpose();
            let answer = answer.map_err(|error| failed(&title(), &error))?;
            if let Some(typing) = &typing {
                // A plugin that says nothing has no such places.
                let typed: Typed = answer.and_then(|answer| serde_json::from_value(answer).ok()).unwrap_or_default();
                typing.went(&arguments[0].to_text(), &typed);
                return Ok(Value::Undefined);
            }
            Ok(answer.filter(|answer| !answer.is_null()).map_or(Value::Undefined, |answer| Value::from_json(&answer)))
        };
        record_typing(world, &title, "call", typing.as_ref(), work).await
    }

    /// Checks what `expect()` was asked to.
    pub async fn expect(&self, world: &World, matcher: &str, not: bool, arguments: &[Value], limit: Option<f64>) -> Flow<()> {
        let title = || format!("expect({}){}.{matcher}()", self.title, if not { ".not" } else { "" });
        let Some(action) = self.connection.action(matcher).filter(|action| action.kind == ActionKind::Expect) else {
            let known = self.connection.known(|kind| kind == ActionKind::Expect);
            return Err(Stop::type_error(format!("{} is not something to expect of this. There is: {known}", title())));
        };
        self.ask(world, action, title, not, arguments, limit).await.map(drop)
    }
}

impl Host for Subject {
    fn kind(&self) -> &'static str {
        "fixture of a plugin"
    }

    fn describe(&self) -> String {
        self.title.clone()
    }

    fn call(self: Rc<Self>, world: Rc<World>, method: Name, arguments: Vec<Value>) -> Local<Flow<Value>> {
        Box::pin(async move {
            if &*method == NEW_SESSION && self.target.is_empty() {
                let options = arguments.first().cloned().unwrap_or_default();
                let (connection, subject) = Connection::open(&world, &self.connection.name, &options).await?;
                self.connection.others.borrow_mut().push(connection);
                return Ok(subject);
            }
            let action =
                self.connection.action(&method).filter(|action| action.kind != ActionKind::Expect && !is_internal(&action.name));
            let Some(action) = action else {
                let known = self.connection.known(|kind| kind != ActionKind::Expect);
                return Err(Stop::type_error(format!("{}.{method} is not a function. There is: {known}", self.title)));
            };
            let title = || self.show_call(&method, &arguments);
            if action.kind != ActionKind::Select {
                let limit = world.option("actionTimeout").as_number();
                return self.ask(&world, action, title, false, &arguments, limit).await;
            }
            let mut target = self.target.clone();
            target.push((Arc::clone(&method), to_args(&arguments)));
            let lost = [self.lost.clone(), lost(&method, &arguments)].concat();
            Ok(Value::Host(Rc::new(Self { connection: Rc::clone(&self.connection), target, lost, title: title() })))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_report_shows_neither_the_environment_nor_the_input_of_a_command() {
        let object = |fields: &[(&str, Value)]| {
            Value::object(fields.iter().map(|(name, value)| ((*name).into(), value.clone())).collect())
        };
        let env = object(&[("TOKEN", "secret".into())]);
        let command = Value::from("deploy");
        let shown = |options: Value| show_arguments(&[command.clone(), options]);
        assert_eq!(shown(object(&[("env", env.clone())])), "'deploy'");
        assert_eq!(shown(object(&[("input", "secret".into()), ("cwd", "app".into()), ("env", env)])), "'deploy', { cwd: 'app' }");
        assert_eq!(shown(object(&[("timeout", 5.0.into())])), "'deploy', { timeout: 5 }");
    }
}
