//! Archives of what pages asked of the network, written by one run and played back by another.

use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    rc::Rc,
    time::Duration,
};

use everytest_language::Name;
use serde_json::{Map, Value as Json, json};
use sha1::{Digest, Sha1};
use tokio::{
    sync::Notify,
    task::spawn_local,
    time::{Instant, timeout_at},
};
use url::Url;

use super::{
    World,
    browser::{Context, Page, argument, parsed},
    builtins::now,
    date,
    network::{self, Request},
    request::cookie_pairs,
    value::{Fields, Flow, Stop, Value},
    web::{self, Bytes},
};
use crate::zip::{self, Archive};

type Headers = Vec<(String, String)>;

/// How long an answer may take to end once the context closes. A page can have it all before the browser says so.
const PATIENCE: Duration = Duration::from_millis(500);

/// Where the bodies go.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Content {
    Omit,
    /// Into the archive itself.
    Embed,
    /// Into files next to it.
    Attach,
}

struct Seen {
    request: Rc<Request>,
    page: u64,
    body: RefCell<Option<Vec<u8>>>,
}

impl Seen {
    async fn read(&self, world: &World) {
        if let Some(answer) = self.request.answer().await {
            *self.body.borrow_mut() = answer.body(world).await.ok();
        }
    }
}

struct Visit {
    id: u64,
    started: f64,
    title: RefCell<String>,
    ready: Cell<Option<f64>>,
    loaded: Cell<Option<f64>>,
}

/// Writes down what the pages of a context ask for, until it is closed.
pub struct Recorder {
    path: PathBuf,
    wanted: Value,
    content: Content,
    /// Only what is needed to play it back.
    is_minimal: bool,
    /// The only page it is about.
    page: Option<u64>,
    seen: RefCell<Vec<Rc<Seen>>>,
    visits: RefCell<Vec<Visit>>,
    reading: Cell<usize>,
    read: Notify,
}

fn hash(content: &[u8]) -> String {
    Sha1::digest(content).iter().map(|byte| format!("{byte:02x}")).collect()
}

fn ending(kind: &str) -> &'static str {
    match kind.split(';').next().unwrap_or_default().trim() {
        "text/html" => "html",
        "text/css" => "css",
        "text/javascript" | "application/javascript" => "js",
        "application/json" => "json",
        "image/png" => "png",
        "image/jpeg" => "jpeg",
        "image/svg+xml" => "svg",
        "image/webp" => "webp",
        "text/plain" => "txt",
        _ => "dat",
    }
}

fn is_text(kind: &str) -> bool {
    kind.starts_with("text/") || ["json", "xml", "javascript", "x-www-form-urlencoded"].iter().any(|part| kind.contains(part))
}

fn named(pairs: &Headers) -> Json {
    pairs
        .iter()
        .flat_map(|(name, value)| value.split('\n').map(move |value| json!({ "name": name, "value": value })))
        .collect::<Vec<_>>()
        .into()
}

fn iso(time: f64) -> Json {
    date::date(time).to_json().unwrap_or_default()
}

impl Recorder {
    /// What the `recordHar` option asks for.
    pub fn from_option(world: &World, context: &Context, option: &Value) -> Flow<Self> {
        let path = option.field("path");
        let path = path.as_text().ok_or_else(|| Stop::error("recordHar needs a path"))?;
        let path = world.directory.join(&**path);
        let content = option.field("content").as_text().map(ToString::to_string);
        let content = if option.field("omitContent").is_true() { Some("omit".to_owned()) } else { content };
        let is_minimal = option.field("mode").as_text().is_some_and(|mode| &**mode == "minimal");
        Self::new(context, path, &option.field("urlFilter"), content.as_deref(), is_minimal, None)
    }

    /// For a trace, which keeps everything.
    pub fn for_trace() -> Self {
        Self {
            path: PathBuf::new(),
            wanted: Value::Undefined,
            content: Content::Attach,
            is_minimal: false,
            page: None,
            seen: RefCell::default(),
            visits: RefCell::default(),
            reading: Cell::default(),
            read: Notify::new(),
        }
    }

    /// What it saw so far, and the bodies by their names.
    pub async fn entries(&self, world: &Rc<World>) -> (Vec<Json>, BTreeMap<String, Vec<u8>>) {
        self.settled().await;
        let seen = self.seen.borrow().clone();
        let (mut entries, mut files) = (Vec::new(), BTreeMap::new());
        for seen in seen {
            if let Some(mut entry) = self.describe(world, &seen, &mut files).await {
                entry["_at"] = seen.request.began().into();
                if let Some(file) = entry["response"]["content"]["_file"].as_str() {
                    entry["response"]["content"]["_file"] = format!("resources/{file}").into();
                }
                entries.push(entry);
            }
        }
        (entries, files)
    }

    /// Waits for the bodies that are on their way.
    async fn settled(&self) {
        loop {
            let read = self.read.notified();
            if self.reading.get() == 0 {
                return;
            }
            read.await;
        }
    }

    /// Reads the bodies of answers that have begun but not ended, as nobody tells it of their end any more.
    async fn read_last(&self, world: &Rc<World>) {
        if self.content == Content::Omit {
            return;
        }
        let last = self.seen.borrow().iter().filter(|seen| seen.request.is_arriving()).cloned().collect::<Vec<_>>();
        let last = last.into_iter().map(|seen| {
            let world = Rc::clone(world);
            spawn_local(async move { seen.read(&world).await })
        });
        let last = last.collect::<Vec<_>>();
        let until = Instant::now() + PATIENCE;
        for mut reading in last {
            if timeout_at(until, &mut reading).await.is_err() {
                reading.abort();
            }
        }
    }

    fn new(
        context: &Context,
        path: PathBuf,
        url: &Value,
        content: Option<&str>,
        is_minimal: bool,
        page: Option<u64>,
    ) -> Flow<Self> {
        let is_zip = path.extension().is_some_and(|extension| extension == "zip");
        let content = match content {
            Some("omit") => Content::Omit,
            Some("embed") => Content::Embed,
            Some("attach") => Content::Attach,
            _ if is_zip => Content::Attach,
            _ => Content::Embed,
        };
        Ok(Self {
            path,
            wanted: context.url_pattern(url)?,
            content,
            is_minimal,
            page,
            seen: RefCell::default(),
            visits: RefCell::default(),
            reading: Cell::default(),
            read: Notify::new(),
        })
    }

    /// Takes in an event of a page.
    pub fn hear(self: &Rc<Self>, world: &Rc<World>, page: &Rc<Page>, event: &str, value: &Value) {
        if self.page.is_some_and(|only| only != page.id()) {
            return;
        }
        let request = value.as_host::<Request>();
        match (event, request) {
            ("request", Some(request)) => {
                let visits = &mut *self.visits.borrow_mut();
                let is_new = request.is_navigation() && !request.is_in_frame();
                if is_new || !visits.iter().any(|visit| visit.id == page.id()) {
                    visits.retain(|visit| visit.id != page.id());
                    let started = request.began();
                    let (ready, loaded) = (Cell::default(), Cell::default());
                    visits.push(Visit { id: page.id(), started, title: RefCell::default(), ready, loaded });
                }
                self.seen.borrow_mut().push(Rc::new(Seen { request, page: page.id(), body: RefCell::default() }));
            }
            ("requestfinished", Some(request)) if self.content != Content::Omit => {
                let seen = self.seen.borrow().iter().rev().find(|seen| Rc::ptr_eq(&seen.request, &request)).cloned();
                let Some(seen) = seen else { return };
                // It may be gone as soon as the page moves on.
                self.reading.set(self.reading.get() + 1);
                let (recorder, world) = (Rc::clone(self), Rc::clone(world));
                spawn_local(async move {
                    seen.read(&world).await;
                    recorder.reading.set(recorder.reading.get() - 1);
                    recorder.read.notify_waiters();
                });
            }
            ("load" | "domcontentloaded", _) => {
                let visits = self.visits.borrow();
                let Some(visit) = visits.iter().find(|visit| visit.id == page.id()) else { return };
                let place = if event == "load" { &visit.loaded } else { &visit.ready };
                place.set(Some(now() - visit.started));
            }
            _ => {}
        }
    }

    async fn describe(&self, world: &Rc<World>, seen: &Seen, files: &mut BTreeMap<String, Vec<u8>>) -> Option<Json> {
        let request = &seen.request;
        let url = request.url();
        if !self.wanted.is_nothing() && !network::is_meant(world, &self.wanted, &url).await.unwrap_or_default() {
            return None;
        }
        let headers = request.sent_headers();
        let cookies = |header: Option<&str>| -> Json {
            let pairs = header.into_iter().flat_map(cookie_pairs);
            pairs.map(|(name, value)| json!({ "name": name, "value": value })).collect::<Vec<_>>().into()
        };
        let query: Vec<_> = Url::parse(&url)
            .ok()
            .into_iter()
            .flat_map(|url| url.query_pairs().map(|(name, value)| json!({ "name": name, "value": value })).collect::<Vec<_>>())
            .collect();
        let mut asked = json!({
            "method": request.method(), "url": url, "httpVersion": "HTTP/1.1", "cookies": [], "headers": named(&headers),
            "queryString": query, "headersSize": -1, "bodySize": -1,
        });
        if let Some(body) = request.body().filter(|body| !body.is_empty()) {
            let kind = network::header(&headers, "content-type").unwrap_or("application/octet-stream");
            asked["postData"] = json!({ "mimeType": kind, "text": String::from_utf8_lossy(&body), "params": [] });
            asked["bodySize"] = body.len().into();
        }
        let sizes = request.sizes();
        let timing = request.timing();
        let mut answered = json!({
            "status": -1, "statusText": "", "httpVersion": "HTTP/1.1", "cookies": [], "headers": [],
            "content": { "size": -1, "mimeType": "x-unknown" }, "headersSize": -1, "bodySize": -1, "redirectURL": "",
        });
        let mut entry = json!({
            "startedDateTime": iso(timing.start), "time": timing.total(), "cache": {}, "timings": timing.describe(),
        });
        if let Some(answer) = request.answered() {
            let headers = answer.received_headers();
            let kind = network::header(&headers, "content-type").unwrap_or("x-unknown").to_owned();
            let target = network::header(&headers, "location").filter(|_| (300..400).contains(&answer.status()));
            let target = target.and_then(|target| Url::parse(&url).ok()?.join(target).ok()).map_or_else(String::new, Into::into);
            let mut content = json!({ "size": -1, "mimeType": kind });
            if let Some(body) = &*seen.body.borrow() {
                content["size"] = body.len().into();
                match self.content {
                    Content::Attach if !body.is_empty() => {
                        let name = format!("{}.{}", hash(body), ending(&kind));
                        content["_file"] = name.as_str().into();
                        files.insert(name, body.clone());
                    }
                    Content::Embed if is_text(&kind) => content["text"] = String::from_utf8_lossy(body).into(),
                    Content::Embed => {
                        content["text"] = web::to_base64(body).into();
                        content["encoding"] = "base64".into();
                    }
                    _ => {}
                }
            }
            answered = json!({
                "status": answer.status(), "statusText": answer.status_text(), "httpVersion": answer.version(),
                "cookies": [], "headers": named(&headers), "content": content, "headersSize": -1, "bodySize": -1,
                "redirectURL": target,
            });
            asked["httpVersion"] = answer.version().into();
            if !self.is_minimal {
                let (address, port) = answer.server();
                entry["serverIPAddress"] = address.into();
                entry["_serverPort"] = port.into();
                answered["headersSize"] = sizes.answer_headers.into();
                answered["bodySize"] = sizes.answer_body.into();
                answered["_transferSize"] = (sizes.answer_headers + sizes.answer_body).into();
                answered["cookies"] = set_cookies(&headers);
            }
        }
        if let Some(failure) = request.failed() {
            answered["_failureText"] = failure.into();
        }
        if self.is_minimal {
            entry["time"] = (-1).into();
            entry["timings"] = json!({ "send": -1, "wait": -1, "receive": -1 });
        } else {
            asked["cookies"] = cookies(network::header(&headers, "cookie"));
            asked["headersSize"] = sizes.headers.into();
            asked["bodySize"] = sizes.body.into();
            entry["pageref"] = format!("page_{}", seen.page).into();
        }
        entry["request"] = asked;
        entry["response"] = answered;
        Some(entry)
    }

    /// Writes the archive, once every body has arrived.
    pub async fn finish(&self, world: &Rc<World>, context: &Context) -> Flow<()> {
        self.read_last(world).await;
        self.settled().await;
        for page in context.open_pages() {
            let title = page.tell_plugin(world, "title", json!({})).await;
            if let Some(title) = title.ok().and_then(|title| parsed::<String>(title.as_ref()).ok())
                && let Some(visit) = self.visits.borrow().iter().find(|visit| visit.id == page.id())
            {
                *visit.title.borrow_mut() = title;
            }
        }
        let seen = self.seen.take();
        let mut files = BTreeMap::new();
        let mut entries = Vec::new();
        for seen in &seen {
            entries.extend(self.describe(world, seen, &mut files).await);
        }
        let mut log = json!({
            "version": "1.2", "creator": { "name": "EveryTest", "version": env!("CARGO_PKG_VERSION") },
            "browser": { "name": "chromium", "version": "" }, "entries": entries,
        });
        if !self.is_minimal {
            let visits = self.visits.borrow();
            let pages = visits.iter().map(|visit| {
                json!({
                    "startedDateTime": iso(visit.started), "id": format!("page_{}", visit.id), "title": *visit.title.borrow(),
                    "pageTimings": { "onContentLoad": visit.ready.get().unwrap_or(-1.0), "onLoad": visit.loaded.get().unwrap_or(-1.0) },
                })
            });
            log["pages"] = pages.collect::<Vec<_>>().into();
        }
        let har = serde_json::to_vec_pretty(&json!({ "log": log })).unwrap_or_default();
        self.save(&har, &files).map_err(|error| Stop::error(format!("cannot write {}: {error}", self.path.display())))
    }

    fn save(&self, har: &[u8], files: &BTreeMap<String, Vec<u8>>) -> std::io::Result<()> {
        let folder = self.path.parent().unwrap_or(Path::new("."));
        fs::create_dir_all(folder)?;
        if self.path.extension().is_some_and(|extension| extension == "zip") {
            let mut archive = Archive::default();
            for (name, content) in files {
                archive.add(name, content);
            }
            archive.add("har.har", har);
            return fs::write(&self.path, archive.finish());
        }
        for (name, content) in files {
            fs::write(folder.join(name), content)?;
        }
        fs::write(&self.path, har)
    }
}

/// The cookies that an answer sets.
fn set_cookies(headers: &Headers) -> Json {
    let set = headers.iter().filter(|(name, _)| name == "set-cookie").flat_map(|(_, value)| value.split('\n'));
    let read = |cookie: &str| {
        let mut parts = cookie.split(';').map(|part| part.trim().split_once('=').unwrap_or((part.trim(), "")));
        let (name, value) = parts.next()?;
        let mut described = Map::from_iter([("name".to_owned(), json!(name)), ("value".to_owned(), json!(value))]);
        for (name, value) in parts {
            match &*name.to_ascii_lowercase() {
                "path" => drop(described.insert("path".into(), value.into())),
                "domain" => drop(described.insert("domain".into(), value.into())),
                "expires" => drop(described.insert("expires".into(), iso(date::parse(value)))),
                "samesite" => drop(described.insert("sameSite".into(), value.into())),
                "httponly" => drop(described.insert("httpOnly".into(), true.into())),
                "secure" => drop(described.insert("secure".into(), true.into())),
                _ => {}
            }
        }
        Some(Json::from(described))
    };
    set.filter_map(read).collect::<Vec<_>>().into()
}

// --- playing back ---

struct Tape {
    entries: Vec<Json>,
    files: BTreeMap<String, Vec<u8>>,
    folder: PathBuf,
}

impl Tape {
    fn open(path: &Path) -> Flow<Self> {
        let failed = |why: String| Stop::error(format!("cannot read the archive {}: {why}", path.display()));
        let mut content = fs::read(path).map_err(|error| failed(error.to_string()))?;
        let mut files = BTreeMap::new();
        if path.extension().is_some_and(|extension| extension == "zip") {
            files = zip::read(&content).ok_or_else(|| failed("it is damaged".into()))?.into_iter().collect();
            let har = files.keys().find(|name| name.ends_with(".har")).cloned();
            content = har.and_then(|name| files.remove(&name)).ok_or_else(|| failed("there is no .har file in it".into()))?;
        }
        let mut har: Json = serde_json::from_slice(&content).map_err(|error| failed(error.to_string()))?;
        let entries = har["log"]["entries"].take();
        let Json::Array(entries) = entries else { return Err(failed("there are no entries in it".into())) };
        Ok(Self { entries, files, folder: path.parent().unwrap_or(Path::new(".")).to_owned() })
    }

    fn body(&self, content: &Json) -> Vec<u8> {
        if let Some(file) = content["_file"].as_str() {
            return self.files.get(file).cloned().or_else(|| fs::read(self.folder.join(file)).ok()).unwrap_or_default();
        }
        let text = content["text"].as_str().unwrap_or_default();
        if content["encoding"] == "base64" { web::from_base64(text) } else { text.as_bytes().to_vec() }
    }

    /// The entry that fits a request best: same method, address and body, and as many equal headers as there are.
    fn find(&self, request: &Request) -> Option<&Json> {
        let (mut url, mut method, body) = (request.url(), request.method(), request.body());
        let headers = request.headers();
        // An archive may send a request in circles.
        for _ in 0..20 {
            let fits = |entry: &&Json| {
                let asked = &entry["request"];
                let has_body = method != "POST"
                    || body.as_ref().is_none_or(|body| {
                        let data = &asked["postData"];
                        data.is_null() || self.body(data) == *body
                    });
                asked["url"] == url.as_str() && asked["method"] == method.as_str() && has_body
            };
            let alike = |entry: &&Json| {
                let known = entry["request"]["headers"].as_array().into_iter().flatten();
                known
                    .filter(|known| {
                        let name = known["name"].as_str().unwrap_or_default().to_ascii_lowercase();
                        network::header(&headers, &name) == known["value"].as_str()
                    })
                    .count()
            };
            // Of equals the first one counts.
            let best = self.entries.iter().filter(fits).rev().max_by_key(alike)?;
            let answer = &best["response"];
            let target = answer["headers"].as_array().into_iter().flatten();
            let target =
                target.filter(|header| header["name"].as_str().is_some_and(|name| name.eq_ignore_ascii_case("location")));
            let target = target.filter_map(|header| header["value"].as_str()).next();
            let status = answer["status"].as_u64().unwrap_or_default();
            let (Some(target), 301 | 302 | 303 | 307 | 308) = (target, status) else { return Some(best) };
            url = Url::parse(&url).ok()?.join(target).ok()?.into();
            let is_changed =
                (matches!(status, 301 | 302) && method == "POST") || (status == 303 && !matches!(&*method, "GET" | "HEAD"));
            if is_changed {
                method = "GET".to_owned();
            }
        }
        None
    }
}

/// What `routeFromHAR` was asked for.
pub enum Plan {
    /// Answers requests to these addresses with a function.
    Play {
        url: Value,
        handler: Value,
    },
    Record(Rc<Recorder>),
}

pub fn plan(world: &World, context: &Context, page: Option<u64>, arguments: &[Value]) -> Flow<Plan> {
    let (path, options) = (argument(arguments, 0).to_text(), argument(arguments, 1));
    let path = world.directory.join(path);
    let url = options.field("url");
    if options.field("update").is_true() {
        let content = options.field("updateContent").as_text().map_or("attach".to_owned(), ToString::to_string);
        let is_minimal = options.field("updateMode").as_text().is_none_or(|mode| &**mode == "minimal");
        return Ok(Plan::Record(Rc::new(Recorder::new(context, path, &url, Some(&content), is_minimal, page)?)));
    }
    let tape = Rc::new(Tape::open(&path)?);
    let falls_back = options.field("notFound").as_text().is_some_and(|what| &**what == "fallback");
    let handler = Value::native("playBack", move |world, arguments| {
        let tape = Rc::clone(&tape);
        async move {
            let (route, request) = (argument(&arguments, 0), argument(&arguments, 1));
            let (Value::Host(route), Some(request)) = (route, request.as_host::<Request>()) else { return Ok(Value::Undefined) };
            let Some(entry) = tape.find(&request) else {
                let decision: Name = if falls_back { "fallback" } else { "abort" }.into();
                return route.call(world, decision, Vec::new()).await;
            };
            let answer = &entry["response"];
            if answer["status"].as_i64().is_none_or(|status| status < 100) {
                return route.call(world, "abort".into(), Vec::new()).await;
            }
            let mut headers = Fields::new();
            for header in answer["headers"].as_array().into_iter().flatten() {
                let (name, value) = (header["name"].as_str().unwrap_or_default(), header["value"].as_str().unwrap_or_default());
                // The body is kept unpacked.
                if name.starts_with(':') || ["content-encoding", "transfer-encoding"].contains(&&*name.to_ascii_lowercase()) {
                    continue;
                }
                let name = Name::from(name.to_ascii_lowercase());
                let value = match headers.get(&name) {
                    Some(known) => format!("{}\n{value}", known.to_text()),
                    None => value.to_owned(),
                };
                headers.insert(name, value.into());
            }
            let fulfilled = [
                (Name::from("status"), Value::from_json(&answer["status"])),
                ("headers".into(), Value::object(headers)),
                ("body".into(), Bytes::value(tape.body(&answer["content"]))),
            ];
            route.call(world, "fulfill".into(), vec![Value::object(fulfilled.into_iter().collect())]).await
        }
    });
    Ok(Plan::Play { url, handler })
}
