//! The way to the parts of a project that cannot be translated. A helper in Node runs them, one call at a time.
//!
//! Data travels as a copy. Everything else stays with the helper, and a [`Remote`] stands for it here.

use std::{
    cell::{self, Cell, RefCell},
    collections::{BTreeSet, HashMap},
    env,
    future::poll_fn,
    path::Path,
    pin::pin,
    rc::{Rc, Weak},
    task::Poll,
};

use everytest_language::{Function, Method, MethodKind, Name, SYMBOL};
use serde_json::{Map, Value as Json, json};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    process::{Child, Command},
    sync::{OnceCell, mpsc, oneshot},
};

use super::{
    World,
    bigint::Big,
    builtins, date,
    interpret::{call_on_and_wait, start},
    journal::perform,
    steps::record,
    value::{ClassValue, Fields, Flow, Host, Local, Stop, Thrown, Value},
    web::{self, Address, Bytes, Memory},
};
use crate::{
    door::{self, Door},
    node,
    output::Output,
    runtime, starting,
    worker::forward,
};

/// Global names that lead to the helper.
pub const GLOBALS: &[&str] = &[
    "AbortController",
    "AbortSignal",
    "Blob",
    "File",
    "FormData",
    "Headers",
    "Intl",
    "Request",
    "Response",
    "TextDecoder",
    "TextEncoder",
    "BigInt64Array",
    "BigUint64Array",
    "Float32Array",
    "Float64Array",
    "Int16Array",
    "Int32Array",
    "Int8Array",
    "Uint16Array",
    "Uint32Array",
    "Uint8Array",
    "Uint8ClampedArray",
    "atob",
    "btoa",
    "crypto",
    "fetch",
    "performance",
];

/// Starts the helper when it is first needed.
#[derive(Default)]
pub struct Bridge {
    helper: OnceCell<Rc<Helper>>,
}

struct Helper {
    /// Dies with the worker.
    _process: Child,
    outgoing: mpsc::UnboundedSender<Json>,
    next: Cell<u64>,
    /// How often Node was given something to do. Until the next time, nothing changes there.
    turn: Cell<u64>,
    /// Whether Node does nothing until it is asked again.
    is_still: Cell<bool>,
    waiting: RefCell<HashMap<u64, oneshot::Sender<Json>>>,
    /// Nothing more will come from Node.
    is_gone: Cell<bool>,
    remotes: RefCell<HashMap<u64, Weak<Remote>>>,
    /// Each `Buffer` that both sides have.
    buffers: RefCell<HashMap<u64, Weak<Bytes>>>,
    next_buffer: Cell<u64>,
    callbacks: RefCell<Vec<Value>>,
    /// Lists and objects that modules export, with what the helper knows of them.
    shared: RefCell<HashMap<u64, Shared>>,
    environment: RefCell<Fields>,
    /// Objects that are partly the test's. Nobody else keeps that part when only Node holds them for a while.
    extended: RefCell<Vec<Rc<Remote>>>,
}

struct Shared {
    value: Value,
    /// What the helper knows of it.
    known: Json,
    /// All it consisted of then, if that says everything about it.
    parts: Option<Vec<Value>>,
}

impl Shared {
    fn new(value: Value, known: Json) -> Self {
        let mut parts = Vec::new();
        let says_all = every_part(&value, 0, &mut |part| {
            parts.push(part.clone());
            true
        });
        Self { value, known, parts: says_all.then_some(parts) }
    }

    fn is_as_known(&self) -> bool {
        let Some(parts) = &self.parts else { return false };
        let mut parts = parts.iter();
        every_part(&self.value, 0, &mut |part| match (part, parts.next()) {
            (Value::Number(now), Some(Value::Number(then))) => now.to_bits() == then.to_bits(),
            (now, Some(then)) => now.is_identical(then),
            (_, None) => false,
        }) && parts.next().is_none()
    }
}

/// Goes through a list or an object and all in it while `is_fine`. Whether it came to the end, and nothing was there
/// that can change by itself.
fn every_part(value: &Value, depth: usize, is_fine: &mut impl FnMut(&Value) -> bool) -> bool {
    const DEEPEST: usize = 100;
    match value {
        Value::List(items) if depth < DEEPEST => {
            let items = items.borrow();
            is_fine(value) && is_fine(&items.len().into()) && items.iter().all(|item| every_part(item, depth + 1, is_fine))
        }
        Value::Object(object) if depth < DEEPEST && object.class.is_none() => {
            let fields = object.fields.borrow();
            is_fine(value)
                && is_fine(&fields.len().into())
                && fields.iter().all(|(name, field)| is_fine(&Value::Text(name.clone())) && every_part(field, depth + 1, is_fine))
        }
        Value::Host(_) => value.as_host::<Remote>().is_some() && is_fine(value),
        Value::Undefined | Value::Null | Value::Bool(_) | Value::Number(_) | Value::Text(_) | Value::Function(_) => {
            is_fine(value)
        }
        _ => false,
    }
}

/// The name of the first `Buffer` made here. Node counts its own things from one.
const FIRST_BUFFER: u64 = 1 << 50;

/// Something that lives in the helper.
pub struct Remote {
    helper: Weak<Helper>,
    id: u64,
    /// The name of its class.
    pub kind: String,
    text: String,
    pub is_callable: bool,
    pub is_error: bool,
    /// Whether it still has to be waited for, such as a query that has not begun.
    pub is_pending: bool,
    /// How often the helper told of it. It is kept there until all of them are taken back.
    received: Cell<u64>,
    part: RefCell<Option<Part>>,
    /// How many numbers an array has, and the turn of the helper that is from.
    length: RefCell<Option<(u64, Value)>>,
    /// What `Number(…)` makes of it, if that never changes.
    number: Cell<Option<f64>>,
    /// What it has here, if a class of the test made it.
    pub own: cell::OnceCell<Own>,
}

/// The part of an object in Node that is the test's.
pub struct Own {
    pub class: Rc<ClassValue>,
    /// What cannot go to Node, such as its lists, which would be copies there.
    pub fields: RefCell<Fields>,
}

/// Some numbers of an array, as they are in one turn of the helper.
struct Part {
    turn: u64,
    from: usize,
    items: Items,
}

enum Items {
    Bytes(Vec<u8>),
    Values(Vec<Value>),
}

impl Items {
    fn len(&self) -> usize {
        match self {
            Self::Bytes(bytes) => bytes.len(),
            Self::Values(values) => values.len(),
        }
    }

    fn get(&self, index: usize) -> Option<Value> {
        match self {
            Self::Bytes(bytes) => bytes.get(index).map(|byte| f64::from(*byte).into()),
            Self::Values(values) => values.get(index).cloned(),
        }
    }
}

/// Arrays of numbers, whose items are asked for many at once.
const TYPED_ARRAYS: &[&str] = &[
    "BigInt64Array",
    "BigUint64Array",
    "Float32Array",
    "Float64Array",
    "Int16Array",
    "Int32Array",
    "Int8Array",
    "Uint16Array",
    "Uint32Array",
    "Uint8Array",
    "Uint8ClampedArray",
];

impl Drop for Remote {
    fn drop(&mut self) {
        if let Some(helper) = self.helper.upgrade() {
            helper.remotes.borrow_mut().remove(&self.id);
            helper.buffers.borrow_mut().remove(&self.id);
            let _ = helper.outgoing.send(json!({ "drop": [[self.id, self.received.get()]] }));
        }
    }
}

impl Bridge {
    async fn helper(&self, world: &Rc<World>) -> Flow<&Rc<Helper>> {
        self.helper.get_or_try_init(|| Helper::start(world)).await
    }

    /// What `specifier` exports when `from` imports it: only `names`, if given, as the rest can be large.
    pub async fn load(&self, world: &Rc<World>, from: &Path, specifier: &str, names: Option<&BTreeSet<Name>>) -> Flow<Value> {
        let names = names.map(|names| names.iter().map(|name| &**name).collect::<Vec<_>>());
        self.helper(world).await?.ask(world, "load", json!({ "from": from, "specifier": specifier, "names": names })).await
    }

    /// Writes a date as `method` does, by the rules of a language and a country.
    pub async fn format_date(&self, world: &Rc<World>, time: f64, method: &str, arguments: Vec<Value>) -> Flow<Value> {
        let arguments: Vec<_> = arguments.iter().map(Value::to_json).collect();
        self.helper(world).await?.ask(world, "date", json!({ "time": time, "method": method, "args": arguments })).await
    }

    pub async fn global(&self, world: &Rc<World>, name: &str) -> Flow<Value> {
        self.helper(world).await?.ask(world, "global", json!({ "name": name })).await
    }
}

/// Fetches what large buffers hold that are among `values` or in them, for what looks at them from here.
pub async fn read(world: &Rc<World>, values: &[Value]) -> Flow<()> {
    fn look(value: &Value, depth: usize, found: &mut Vec<Rc<Bytes>>) {
        match value {
            Value::Host(_) => found.extend(value.as_host::<Bytes>().filter(|bytes| bytes.is_unread())),
            Value::List(items) if depth > 0 => items.borrow().iter().for_each(|item| look(item, depth - 1, found)),
            Value::Object(object) if depth > 0 => {
                object.fields.borrow().values().for_each(|field| look(field, depth - 1, found));
            }
            _ => {}
        }
    }
    if !has_unread(world) {
        return Ok(());
    }
    let mut found = Vec::new();
    values.iter().for_each(|value| look(value, 5, &mut found));
    for bytes in found {
        let origin = bytes.origin.borrow().clone();
        if let Some(origin) = origin {
            let content = origin.helper()?.ask(world, "content", json!({ "id": origin.id })).await?;
            bytes.replace(web::from_base64(&content.to_text()));
        }
    }
    Ok(())
}

/// Whether there is a buffer of which only Node knows what it holds.
pub fn has_unread(world: &World) -> bool {
    let Some(helper) = world.bridge.helper.get() else { return false };
    helper.buffers.borrow().values().filter_map(Weak::upgrade).any(|bytes| bytes.is_unread())
}

/// Whether a value is or holds something that lives in the helper, so that it cannot be looked at from here.
pub fn holds_remote(value: &Value) -> bool {
    fn look(value: &Value, depth: usize) -> bool {
        match value {
            Value::Host(_) => value.as_host::<Remote>().is_some(),
            Value::List(items) if depth > 0 => items.borrow().iter().any(|item| look(item, depth - 1)),
            Value::Object(object) if depth > 0 => object.fields.borrow().values().any(|field| look(field, depth - 1)),
            _ => false,
        }
    }
    look(value, 20)
}

/// Refuses what would go wrong unnoticed.
pub fn only_local(value: &Value, what: &str) -> Flow<()> {
    if holds_remote(value) { Err(Stop::gap(format_args!("{what} of something that lives in Node"))) } else { Ok(()) }
}

impl Helper {
    async fn start(world: &Rc<World>) -> Flow<Rc<Self>> {
        let failed = |what: &str| {
            let what = what.to_owned();
            move |error: std::io::Error| Stop::error(format!("cannot {what}: {error}"))
        };
        let name = format!("everytest-{}-{}-helper.sock", std::process::id(), world.line.worker);
        let mut door = Door::open(&name).map_err(failed("listen for the helper"))?;
        // What Node reads comes through a pipe of its own on Windows.
        let back = cfg!(windows).then(|| Door::open(&format!("{name}-back"))).transpose();
        let mut back = back.map_err(failed("listen for the helper"))?;
        let ours = |name| runtime::script(name).map_err(|error| Stop::error(error.to_string()));
        let (start, script) = (ours("start.cjs")?, ours("helper.mjs")?);
        let environment = environment_of(world);
        let named = environment.get(node::NAMED).map(Value::to_text);
        let program = node::program(named.as_deref());
        let mut command = Command::new(&program);
        command
            .args(["--disable-warning=ExperimentalWarning", "--enable-source-maps"])
            .arg(start)
            .arg(script)
            .arg(door.place())
            .current_dir(&world.directory)
            .env_clear()
            .envs(environment.iter().map(|(name, value)| (name.to_string(), value.to_text())))
            .env(runtime::EXECUTABLE, env::current_exe().unwrap_or_default())
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .kill_on_drop(true);
        let mut process = starting::start(&mut command).map_err(|_| Stop::error(node::complaint(&program)))?;
        if let (Some(out), Some(err)) = (process.stdout.take(), process.stderr.take()) {
            tokio::task::spawn_local(forward(out, Output::Out, world.console.clone(), None));
            tokio::task::spawn_local(forward(err, Output::Err, world.console.clone(), None));
        }
        let accepted = async {
            let (reader, writer) = door.accept().await?;
            let Some(back) = &mut back else { return Ok((reader, writer)) };
            Ok((reader, back.accept().await?.1))
        };
        let (reader, writer) = tokio::select! {
            accepted = accepted => accepted.map_err(failed("reach the helper"))?,
            _ = process.wait() => return Err(Stop::error(node::complaint(&program))),
        };

        let (outgoing, messages) = mpsc::unbounded_channel();
        let helper = Rc::new(Self {
            _process: process,
            outgoing,
            next: Cell::default(),
            turn: Cell::default(),
            is_still: Cell::default(),
            waiting: RefCell::default(),
            is_gone: Cell::default(),
            remotes: RefCell::default(),
            buffers: RefCell::default(),
            next_buffer: Cell::new(FIRST_BUFFER),
            callbacks: RefCell::default(),
            shared: RefCell::default(),
            environment: RefCell::new(environment),
            extended: RefCell::default(),
        });
        tokio::task::spawn_local(write(writer, messages));
        tokio::task::spawn_local(listen(Rc::downgrade(&helper), Rc::downgrade(world), BufReader::new(reader)));
        Ok(helper)
    }

    /// Sends a message, with everything the helper has to know before it reads it.
    fn send(self: &Rc<Self>, world: &Rc<World>, mut message: Json) -> Flow<()> {
        let mut changed = Vec::new();
        for (id, shared) in &mut *self.shared.borrow_mut() {
            if shared.is_as_known() {
                continue;
            }
            let now = self.pack(&shared.value)?;
            if now != shared.known {
                changed.push(json!([id, now]));
            }
            *shared = Shared::new(shared.value.clone(), now);
        }
        if !changed.is_empty() {
            message["shared"] = changed.into();
        }
        if let Value::Object(environment) = &world.environment {
            let environment = environment.fields.borrow();
            let mut known = self.environment.borrow_mut();
            let changed: Vec<_> = environment
                .iter()
                .filter(|(name, value)| known.get(*name).is_none_or(|known| !known.is_identical(value)))
                .map(|(name, value)| json!([&**name, value.to_text()]))
                .chain(known.keys().filter(|name| !environment.contains_key(*name)).map(|name| json!([&**name, null])))
                .collect();
            if !changed.is_empty() {
                message["env"] = changed.into();
                known.clone_from(&environment);
            }
        }
        // To look at the numbers of one array changes none of another.
        let only_looks = message["op"] == "part" && message.get("shared").is_none();
        if !(only_looks && self.is_still.get()) {
            self.is_still.set(false);
            self.turn.set(self.turn.get() + 1);
        }
        self.outgoing.send(message).map_err(|_| Stop::error("the helper in Node is gone"))
    }

    /// Takes over what the helper changed.
    fn catch_up(self: &Rc<Self>, world: &World, message: &Json) -> Flow<()> {
        for change in message["shared"].as_array().into_iter().flatten() {
            self.cannot_repeat(world);
            let id = change[0].as_u64().unwrap_or_default();
            let buffer = self.buffers.borrow().get(&id).and_then(Weak::upgrade);
            if let Some(buffer) = buffer {
                match change[1].as_str() {
                    Some(content) => buffer.replace(web::from_base64(content)),
                    None => buffer.forget(),
                }
                continue;
            }
            let known = self.shared.borrow().get(&id).map(|shared| shared.value.clone());
            let Some(value) = known else { continue };
            match (&value, self.unpack(&change[1])?) {
                (Value::List(old), Value::List(new)) => *old.borrow_mut() = new.take(),
                (Value::Object(old), Value::Object(new)) => *old.fields.borrow_mut() = new.fields.take(),
                _ => {}
            }
            // While the list is taken, packing looks into the value instead of only naming it.
            let mut shared = self.shared.borrow_mut();
            let known = self.pack(&value)?;
            shared.insert(id, Shared::new(value, known));
        }
        if let (Some(changes), Value::Object(environment)) = (message["env"].as_array(), &world.environment) {
            for change in changes {
                let name = change[0].as_str().unwrap_or_default();
                match change[1].as_str() {
                    Some(value) => drop(environment.fields.borrow_mut().insert(name.into(), value.into())),
                    None => drop(environment.fields.borrow_mut().shift_remove(name)),
                }
            }
            *self.environment.borrow_mut() = environment_of(world);
        }
        Ok(())
    }

    /// Something the test does.
    async fn ask(self: &Rc<Self>, world: &Rc<World>, operation: &str, message: Json) -> Flow<Value> {
        let is_read = matches!(operation, "content" | "count" | "get" | "list" | "number" | "part" | "text");
        let key = || format!("{operation} {message}");
        let done = perform(world, key, is_read, None, self.send_and_wait(world, operation, message.clone())).await;
        done.unwrap_or_else(|_| Err(Stop::error("the test changed before the step it stopped at")))
    }

    /// What happened cannot be answered again from memory.
    fn cannot_repeat(&self, world: &World) {
        if let Some(journal) = &*world.journal.borrow() {
            journal.cannot_repeat.set(true);
        }
    }

    async fn send_and_wait(self: &Rc<Self>, world: &Rc<World>, operation: &str, mut message: Json) -> Flow<Value> {
        if self.is_gone.get() {
            return Err(Stop::error("the helper in Node is gone"));
        }
        let call = self.next.get();
        self.next.set(call + 1);
        message["call"] = call.into();
        message["op"] = operation.into();
        let (sender, answer) = oneshot::channel();
        self.waiting.borrow_mut().insert(call, sender);
        self.send(world, message)?;
        let answer = answer.await.map_err(|_| Stop::error("the helper in Node stopped"))?;
        if let Some(error) = answer.get("error") {
            return Err(thrown(error));
        }
        if let Some(reason) = answer["refused"].as_str() {
            return Err(Stop::gap(reason));
        }
        self.unpack(&answer["ok"])
    }

    // --- values on their way ---

    fn pack(self: &Rc<Self>, value: &Value) -> Flow<Json> {
        self.pack_part(value, 0)
    }

    fn pack_part(self: &Rc<Self>, value: &Value, depth: usize) -> Flow<Json> {
        const DEEPEST: usize = 100;
        if depth > DEEPEST {
            return Err(Stop::gap("giving Node a value that holds itself"));
        }
        let shared = |value: &Value| {
            // Not while its own content is being packed.
            let shared = self.shared.try_borrow().ok()?;
            shared.iter().find(|(_, shared)| shared.value.is_identical(value)).map(|(id, _)| json!({ "$": "shared", "id": id }))
        };
        let all = |items: &[Value]| items.iter().map(|item| self.pack_part(item, depth + 1)).collect::<Flow<Vec<_>>>();
        Ok(match value {
            Value::List(items) => match shared(value) {
                Some(shared) => shared,
                None => json!({ "$": "array", "items": all(&items.borrow())? }),
            },
            Value::Object(object) if object.class.is_none() => {
                if let Some(shared) = shared(value) {
                    return Ok(shared);
                }
                let fields = object.fields.borrow();
                let entries = fields.iter().map(|(name, field)| Ok(json!([&**name, self.pack_part(field, depth + 1)?])));
                json!({ "$": "object", "entries": entries.collect::<Flow<Vec<_>>>()? })
            }
            Value::Function(function) => {
                let Function { is_async, has_this, .. } = *function.function;
                json!({ "$": "callback", "id": self.callback(value), "is_async": is_async, "has_this": has_this })
            }
            Value::Host(_) => {
                if let Some(remote) = value.as_host::<Remote>() {
                    json!({ "$": "ref", "id": remote.id })
                } else if let Some(time) = date::time_of(value) {
                    json!({ "$": "date", "value": time })
                } else if let Some((kind, items)) = builtins::items_of(value) {
                    json!({ "$": kind, "items": all(&items)? })
                } else if let Some(bytes) = value.as_host::<Bytes>() {
                    let known = bytes.origin.borrow().as_ref().map(|origin| origin.id);
                    if let Some(id) = known {
                        return Ok(json!({ "$": "ref", "id": id }));
                    }
                    let id = self.next_buffer.replace(self.next_buffer.get() + 1);
                    self.share_buffer(id, &bytes);
                    json!({ "$": "bytes", "id": id, "value": web::to_base64(&bytes.content()) })
                } else if let Some(memory) = value.as_host::<Memory>() {
                    json!({ "$": "memory", "value": web::to_base64(&memory.0) })
                } else if value.as_host::<Big>().is_some() {
                    json!({ "$": "bigint", "value": value.to_text() })
                } else if value.as_host::<Address>().is_some() {
                    json!({ "$": "url", "value": value.to_text() })
                } else {
                    return Err(Stop::gap(format_args!("giving Node a {}", value.to_text())));
                }
            }
            Value::Undefined
            | Value::Null
            | Value::Bool(_)
            | Value::Number(_)
            | Value::Text(_)
            | Value::Regex(_)
            | Value::Error(_) => super::values::pack(value),
            // One of ours, such as what settles a promise.
            Value::Native(_) => json!({ "$": "callback", "id": self.callback(value), "is_async": false }),
            Value::Class(class) if let Some(class) = class.in_node.get() => json!({ "$": "ref", "id": class.id }),
            Value::Class(_) | Value::InPage(_) => {
                return Err(Stop::gap("giving Node a function that is not one of the test"));
            }
            Value::Object(_) => return Err(Stop::gap("giving Node an object of a class")),
            Value::Promise(_) => return Err(Stop::gap("giving Node a promise")),
        })
    }

    fn callback(&self, value: &Value) -> usize {
        let mut callbacks = self.callbacks.borrow_mut();
        let known = callbacks.iter().position(|known| known.is_identical(value));
        known.unwrap_or_else(|| {
            callbacks.push(value.clone());
            callbacks.len() - 1
        })
    }

    fn unpack(self: &Rc<Self>, packed: &Json) -> Flow<Value> {
        super::values::visit(packed, &mut Vec::new(), &|packed| self.remote(packed))
    }

    /// From now on both sides have the same `Buffer`.
    fn share_buffer(self: &Rc<Self>, id: u64, buffer: &Rc<Bytes>) {
        *buffer.origin.borrow_mut() = Some(Rc::new(Remote {
            received: Cell::new(1),
            helper: Rc::downgrade(self),
            id,
            kind: "Buffer".into(),
            text: String::new(),
            is_callable: false,
            is_error: false,
            is_pending: false,
            part: RefCell::default(),
            length: RefCell::default(),
            number: Cell::default(),
            own: cell::OnceCell::new(),
        }));
        self.buffers.borrow_mut().insert(id, Rc::downgrade(buffer));
    }

    /// What only this bridge knows how to read.
    fn remote(self: &Rc<Self>, packed: &Map<String, Json>) -> Flow<Value> {
        let id = packed["id"].as_u64().unwrap_or_default();
        if packed["$"] == "shared" {
            if let Some(Shared { value, .. }) = self.shared.borrow().get(&id) {
                return Ok(value.clone());
            }
            let value = self.unpack(&packed["value"])?;
            let known = self.pack(&value)?;
            self.shared.borrow_mut().insert(id, Shared::new(value.clone(), known));
            return Ok(value);
        }
        if packed["$"] == "bytes" {
            let content = packed.get("value").and_then(Json::as_str).map(web::from_base64);
            let known = self.buffers.borrow().get(&id).and_then(Weak::upgrade);
            if let Some(buffer) = known {
                if let Some(content) = content {
                    buffer.replace(content);
                }
                if let Some(origin) = &*buffer.origin.borrow() {
                    origin.received.set(origin.received.get() + 1);
                }
                return Ok(Value::Host(buffer));
            }
            let length = packed.get("length").and_then(Json::as_u64).and_then(|length| usize::try_from(length).ok());
            let buffer = Rc::new(content.map_or_else(|| Bytes::unread(length.unwrap_or_default()), Bytes::new));
            self.share_buffer(id, &buffer);
            return Ok(Value::Host(buffer));
        }
        if let Some(remote) = self.remotes.borrow().get(&id).and_then(Weak::upgrade) {
            remote.received.set(remote.received.get() + 1);
            return Ok(Value::Host(remote));
        }
        let text = |name: &str| packed.get(name).and_then(Json::as_str).unwrap_or_default().to_owned();
        let holds = |name: &str| packed.get(name).and_then(Json::as_bool).unwrap_or_default();
        let remote = Rc::new(Remote {
            received: Cell::new(1),
            helper: Rc::downgrade(self),
            id,
            kind: text("kind"),
            text: text("text"),
            is_callable: holds("callable"),
            is_error: holds("error"),
            is_pending: holds("thenable"),
            part: RefCell::default(),
            length: RefCell::default(),
            number: Cell::new(packed.get("number").and_then(Json::as_f64)),
            own: cell::OnceCell::new(),
        });
        self.remotes.borrow_mut().insert(id, Rc::downgrade(&remote));
        Ok(Value::Host(remote))
    }
}

fn environment_of(world: &World) -> Fields {
    if let Value::Object(environment) = &world.environment { environment.fields.borrow().clone() } else { Fields::default() }
}

/// An error of the helper, with the place in the project it came from.
fn thrown(error: &Json) -> Stop {
    let text = |name: &str| error[name].as_str().unwrap_or_default();
    let is_ours = |line: &&str| {
        line.trim_start().starts_with("at ")
            && !line.contains("node_modules")
            && !line.contains("node:")
            && !line.contains("/runtime-")
    };
    let place = text("stack").lines().find(is_ours).map(|line| format!("\n    {}", line.trim())).unwrap_or_default();
    Stop::Thrown(Value::Error(Rc::new(Thrown {
        name: text("name").into(),
        message: format!("{}{place}", text("message")),
        at: None,
        is_gap: false,
        object: None,
        members: RefCell::default(),
    })))
}

async fn write(mut writer: door::Writer, mut messages: mpsc::UnboundedReceiver<Json>) {
    while let Some(message) = messages.recv().await {
        let mut line = message.to_string();
        line.push('\n');
        if writer.write_all(line.as_bytes()).await.is_err() {
            return;
        }
    }
}

async fn listen(helper: Weak<Helper>, world: Weak<World>, reader: BufReader<door::Reader>) {
    let mut lines = reader.lines();
    while let Ok(Some(line)) = lines.next_line().await {
        let (Some(helper), Some(world)) = (helper.upgrade(), world.upgrade()) else { return };
        let Ok(message) = serde_json::from_str::<Json>(&line) else { continue };
        if let Err(stop) = helper.catch_up(&world, &message) {
            world.blame(stop);
        }
        if let Some(call) = message["reply"].as_u64() {
            let stands_still = message["stands_still"] == true;
            helper.is_still.set(stands_still);
            if let Some(waiting) = helper.waiting.borrow_mut().remove(&call) {
                let _ = waiting.send(message);
            }
            if !stands_still {
                continue;
            }
            // Node stands still after an answer. This runs once the test waits for something, unless that is Node again.
            let asked = helper.next.get();
            tokio::task::spawn_local(async move {
                if helper.next.get() == asked {
                    helper.is_still.set(false);
                    helper.turn.set(helper.turn.get() + 1);
                    let _ = helper.outgoing.send(json!({ "go_on": true }));
                }
            });
        } else if let Some(fault) = message.get("fault") {
            world.blame(thrown(fault));
        } else if let Some(callback) = message.get("callback") {
            helper.cannot_repeat(&world);
            let callback = callback.clone();
            super::steps::spawn(async move {
                let outcome = async {
                    let index = callback["id"].as_u64().and_then(|id| usize::try_from(id).ok());
                    let function = index.and_then(|index| helper.callbacks.borrow().get(index).cloned()).unwrap_or_default();
                    let arguments = callback["args"].as_array().into_iter().flatten();
                    let arguments = arguments.map(|argument| helper.unpack(argument)).collect::<Flow<Vec<_>>>()?;
                    let this = callback.get("this").map(|this| helper.unpack(this)).transpose()?;
                    let value = call_on_and_wait(&world, &function, this, arguments).await?;
                    helper.pack(&value).map(|packed| (value, packed))
                };
                let mut outcome = pin!(tokio::task::unconstrained(outcome));
                // Whoever called may be holding everything up for the answer, which is fine only while it helps to find it.
                let asked = helper.waiting.borrow().len();
                let at_once = poll_fn(|context| match outcome.as_mut().poll(context) {
                    Poll::Ready(outcome) => Poll::Ready(Some(outcome)),
                    Poll::Pending if helper.waiting.borrow().len() > asked => Poll::Pending,
                    Poll::Pending => Poll::Ready(None),
                });
                let outcome = match at_once.await {
                    Some(outcome) => outcome,
                    None => {
                        if let Err(stop) =
                            helper.send(&world, json!({ "answer": { "call": callback["call"], "is_later": true } }))
                        {
                            world.blame(stop);
                        }
                        outcome.await
                    }
                };
                // The helper forgets what nobody holds here, so the value stays until the answer is on its way.
                let (_value, answer) = match outcome {
                    Ok((value, packed)) => (value, json!({ "call": callback["call"], "ok": packed })),
                    Err(stop) => {
                        let error = json!({ "name": "Error", "message": stop.message() });
                        (Value::default(), json!({ "call": callback["call"], "error": error }))
                    }
                };
                if let Err(stop) = helper.send(&world, json!({ "answer": answer })) {
                    world.blame(stop);
                }
            });
        }
    }
    // Whoever still waits learns that nothing will come.
    if let Some(helper) = helper.upgrade() {
        helper.is_gone.set(true);
        helper.waiting.borrow_mut().clear();
    }
}

impl Remote {
    fn helper(&self) -> Flow<Rc<Helper>> {
        self.helper.upgrade().ok_or_else(|| Stop::error("the helper in Node is gone"))
    }

    pub async fn member(&self, world: &Rc<World>, name: &str) -> Flow<Value> {
        let helper = self.helper()?;
        if self.has_numbers() {
            let index = builtins::index(&name.into());
            if let Some(found) = self.known(helper.turn.get(), name, index) {
                return Ok(found);
            }
            if let Some(index) = index {
                return self.item(world, &helper, index).await;
            }
            if name == "length" {
                self.look(world, &helper, 0, 0).await?;
                return Ok(self.length.borrow().as_ref().map(|(_, length)| length.clone()).unwrap_or_default());
            }
        }
        helper.ask(world, "get", json!({ "id": self.id, "name": name })).await
    }

    /// Whether it is an array of numbers.
    pub fn has_numbers(&self) -> bool {
        TYPED_ARRAYS.contains(&&*self.kind)
    }

    /// What `member` answers, if that takes no question to Node.
    pub fn at_hand(&self, name: &str, index: Option<usize>) -> Option<Value> {
        self.known(self.helper.upgrade()?.turn.get(), name, index)
    }

    /// An item or the length, if it came along with another item and Node did nothing since.
    fn known(&self, turn: u64, name: &str, index: Option<usize>) -> Option<Value> {
        if name == "length" {
            return self.length.borrow().as_ref().filter(|(then, _)| *then == turn).map(|(_, length)| length.clone());
        }
        let part = self.part.borrow();
        let part = part.as_ref().filter(|part| part.turn == turn)?;
        part.items.get(index?.checked_sub(part.from)?)
    }

    /// An item, for which those after it come along: a loop over a picture reads millions.
    async fn item(&self, world: &Rc<World>, helper: &Rc<Helper>, index: usize) -> Flow<Value> {
        const FEWEST: usize = 1 << 10;
        const MOST: usize = 1 << 18;
        // Who walks on behind the last ones gets more each time.
        let count = self.part.borrow().as_ref().map_or(FEWEST, |part| match index.checked_sub(part.from + part.items.len()) {
            Some(0..FEWEST) => (part.items.len() * 4).clamp(FEWEST, MOST),
            _ => FEWEST,
        });
        let (turn, items) = self.look(world, helper, index, count).await?;
        let item = items.get(0).unwrap_or_default();
        *self.part.borrow_mut() = Some(Part { turn, from: index, items });
        Ok(item)
    }

    /// Some numbers of an array, and the turn of the helper they are from. Its length comes along.
    async fn look(&self, world: &Rc<World>, helper: &Rc<Helper>, from: usize, count: usize) -> Flow<(u64, Items)> {
        // How often it has to ask depends on what else goes on.
        helper.cannot_repeat(world);
        let turn = helper.turn.get() + u64::from(!helper.is_still.get());
        let found = helper.ask(world, "part", json!({ "id": self.id, "from": from, "count": count })).await?;
        let Value::List(found) = found else { return Ok((turn, Items::Values(Vec::new()))) };
        let (length, items) = match &found.borrow()[..] {
            [length, Value::Text(bytes)] => (length.clone(), Items::Bytes(web::from_base64(bytes))),
            [length, items @ ..] => (length.clone(), Items::Values(items.to_vec())),
            [] => (Value::Undefined, Items::Values(Vec::new())),
        };
        *self.length.borrow_mut() = Some((turn, length));
        Ok((turn, items))
    }

    pub async fn set(&self, world: &Rc<World>, name: &str, value: &Value) -> Flow<()> {
        self.number.set(None);
        let helper = self.helper()?;
        let value = helper.pack(value)?;
        helper.ask(world, "set", json!({ "id": self.id, "name": name, "value": value })).await.map(drop)
    }

    /// The type and the bytes of a `FormData`, as the option `name` of a request sends it.
    pub async fn form(&self, world: &Rc<World>, name: &str) -> Flow<Value> {
        self.helper()?.ask(world, "form", json!({ "id": self.id, "name": name })).await
    }

    /// Its items, for a loop or a spread.
    pub async fn items(&self, world: &Rc<World>) -> Flow<Value> {
        self.helper()?.ask(world, "list", json!({ "id": self.id })).await
    }

    /// `instanceof` with a class of the language or of Node; of any other nothing is known there.
    pub async fn is_made_by(&self, world: &Rc<World>, maker: &Value) -> Flow<Option<Value>> {
        let maker = match (maker, maker.as_host::<Self>()) {
            (Value::Native(maker), _) => json!({ "name": maker.name }),
            (_, Some(remote)) => json!({ "id": remote.id }),
            (Value::Class(class), _) if let Some(class) = class.in_node.get() => json!({ "id": class.id }),
            _ => return Ok(None),
        };
        self.helper()?.ask(world, "made", json!({ "id": self.id, "by": maker })).await.map(Some)
    }

    pub async fn wait(&self, world: &Rc<World>) -> Flow<Value> {
        self.helper()?.ask(world, "wait", json!({ "id": self.id })).await
    }

    pub async fn construct(&self, world: &Rc<World>, arguments: &[Value]) -> Flow<Value> {
        self.ask_call(world, None, arguments, true, false).await
    }

    /// Makes the class in Node that `class` is, which extends this one.
    pub async fn extend(&self, world: &Rc<World>, class: &Rc<ClassValue>, members: &[(&Method, Value)]) -> Flow<()> {
        let helper = self.helper()?;
        let members = members.iter().map(|(method, value)| {
            if method.name.starts_with(SYMBOL) {
                return Err(Stop::gap("a symbol as the name of a method in a class that extends one in Node"));
            }
            let kind = match method.kind {
                MethodKind::Plain => "value",
                MethodKind::Getter => "get",
                MethodKind::Setter => "set",
            };
            Ok(json!([&*method.name, kind, helper.pack(value)?]))
        });
        let message = json!({ "id": self.id, "name": &*class.class.name, "members": members.collect::<Flow<Vec<_>>>()? });
        if let Some(made) = helper.ask(world, "extend", message).await?.as_host::<Self>() {
            let _ = class.in_node.set(made);
        }
        Ok(())
    }

    /// Makes an object of this class, which is `class` in the test.
    pub async fn make(&self, world: &Rc<World>, class: &Rc<ClassValue>, arguments: &[Value]) -> Flow<Value> {
        let helper = self.helper()?;
        let arguments = arguments.iter().map(|argument| helper.pack(argument)).collect::<Flow<Vec<_>>>()?;
        let made = helper.ask(world, "make", json!({ "id": self.id, "args": arguments })).await?;
        if let Some(remote) = made.as_host::<Self>() {
            let _ = remote.own.set(Own { class: Rc::clone(class), fields: RefCell::default() });
            helper.extended.borrow_mut().push(remote);
        }
        Ok(made)
    }

    /// Changes a member, or gives the object a field of its own.
    pub async fn set_own(&self, world: &Rc<World>, name: &str, value: Value, is_new: bool) -> Flow<()> {
        let Some(own) = self.own.get() else {
            return if name.starts_with('#') {
                Err(Stop::gap("a private member before its object is made"))
            } else {
                self.set(world, name, &value).await
            };
        };
        if name.starts_with('#') {
            own.fields.borrow_mut().insert(name.into(), value);
            return Ok(());
        }
        let is_plain = matches!(value, Value::Undefined | Value::Null | Value::Bool(_) | Value::Number(_) | Value::Text(_));
        let helper = self.helper()?;
        let mut message = json!({ "id": self.id, "name": name, "is_new": is_new, "is_kept": false });
        if is_plain || value.as_host::<Self>().is_some() {
            let was_kept = own.fields.borrow_mut().shift_remove(name).is_some();
            if !is_new && !was_kept {
                return self.set(world, name, &value).await;
            }
            message["is_new"] = true.into();
            message["value"] = helper.pack(&value)?;
            return helper.ask(world, "field", message).await.map(drop);
        }
        message["is_kept"] = true.into();
        if matches!(value, Value::Function(_) | Value::Native(_)) {
            message["value"] = helper.pack(&value)?;
        }
        helper.ask(world, "field", message).await?;
        own.fields.borrow_mut().insert(name.into(), value);
        Ok(())
    }

    /// Calls a method as the class that `class` extends has it.
    pub async fn invoke_super(&self, world: &Rc<World>, class: &Self, name: &str, arguments: &[Value]) -> Flow<Value> {
        let helper = self.helper()?;
        let arguments = arguments.iter().map(|argument| helper.pack(argument)).collect::<Flow<Vec<_>>>()?;
        let message = json!({ "id": self.id, "above": class.id, "name": name, "args": arguments });
        helper.ask(world, "call", message).await
    }

    async fn ask_call(
        &self,
        world: &Rc<World>,
        name: Option<&str>,
        arguments: &[Value],
        is_new: bool,
        awaited: bool,
    ) -> Flow<Value> {
        let helper = self.helper()?;
        let arguments = arguments.iter().map(|argument| helper.pack(argument)).collect::<Flow<Vec<_>>>()?;
        let message = json!({ "id": self.id, "name": name, "args": arguments, "is_new": is_new, "awaited": awaited });
        helper.ask(world, "call", message).await
    }

    /// Calls it, or one of its methods. `awaited` says that nothing is meant to happen until it is done.
    pub async fn invoke(
        &self,
        world: &Rc<World>,
        title: &str,
        name: Option<&str>,
        arguments: &[Value],
        awaited: bool,
    ) -> Flow<Value> {
        if !awaited {
            return self.ask_call(world, name, arguments, false, false).await;
        }
        record(world, || format!("{title}()"), "helper", self.ask_call(world, name, arguments, false, true)).await
    }
}

/// What a value is inside a text, right now.
pub async fn text(world: &Rc<World>, value: &Value) -> Flow<String> {
    match value.as_host::<Remote>() {
        Some(remote) => Ok(remote.helper()?.ask(world, "text", json!({ "id": remote.id })).await?.to_text()),
        None => {
            read(world, std::slice::from_ref(value)).await?;
            Ok(value.to_text())
        }
    }
}

/// The number that a value stands for, as `Number(…)` makes it.
pub async fn number(world: &Rc<World>, value: &Value) -> Flow<f64> {
    match value.as_host::<Remote>() {
        Some(remote) => match remote.number.get() {
            Some(number) => Ok(number),
            None => Ok(remote.helper()?.ask(world, "number", json!({ "id": remote.id })).await?.to_number()),
        },
        None => Ok(super::builtins::to_number(value)),
    }
}

/// Runs a function that only looks at its arguments in Node, and answers what it returns if that is a plain value.
pub async fn count(world: &Rc<World>, code: &str, arguments: &[Value]) -> Flow<Option<Value>> {
    let helper = world.bridge.helper(world).await?;
    let arguments = arguments.iter().map(|argument| helper.pack(argument)).collect::<Flow<Vec<_>>>()?;
    let Value::List(answer) = helper.ask(world, "count", json!({ "code": code, "args": arguments })).await? else {
        return Ok(None);
    };
    Ok(answer.borrow().first().cloned())
}

/// Waits for a value that is still to come, wherever that is.
pub async fn settled(world: &Rc<World>, value: Value) -> Flow<Value> {
    match value.as_host::<Remote>() {
        Some(remote) if remote.is_pending => remote.wait(world).await,
        _ => Ok(value),
    }
}

/// What a promise of the helper is here: work that goes on at the same time.
pub async fn as_promise(world: &Rc<World>, value: Value) -> Value {
    match value.as_host::<Remote>() {
        Some(remote) if remote.is_pending && remote.kind == "Promise" => {
            let begun = world;
            let world = Rc::clone(world);
            Value::Promise(start(begun, Box::pin(async move { remote.wait(&world).await })).await)
        }
        _ => value,
    }
}

impl Host for Remote {
    fn kind(&self) -> &'static str {
        "value in Node"
    }

    fn call(self: Rc<Self>, world: Rc<World>, method: Name, arguments: Vec<Value>) -> Local<Flow<Value>> {
        Box::pin(async move {
            let name = (!method.is_empty()).then_some(&*method);
            let found = self.invoke(&world, name.unwrap_or("function"), name, &arguments, false).await?;
            Ok(as_promise(&world, found).await)
        })
    }

    fn describe(&self) -> String {
        self.text.clone()
    }
}
