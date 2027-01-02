//! Requests, responses and routes as tests see them, built from what the browser plugin tells.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    fs,
    path::Path,
    rc::{Rc, Weak},
};

use everytest_language::Name;
use serde::Deserialize;
use serde_json::{Value as Json, json};
use tokio::sync::{oneshot, watch};
use url::Url;

use super::{
    World,
    browser::Page,
    events::Blame,
    frames::Frame,
    interpret::call_and_wait,
    steps,
    value::{Fields, Flow, Host, Local, Promise, Stop, Value},
    web::{self, Address, Bytes, Query},
};

/// Headers by lowercase name.
pub type Headers = Vec<(String, String)>;

fn headers_of(sent: &Json) -> Headers {
    let headers = sent.as_object().into_iter().flatten();
    headers.map(|(name, value)| (name.to_ascii_lowercase(), Value::from_json(value).to_text())).collect()
}

/// Headers a test gives; those set to nothing are left out.
fn given_headers(given: &Value) -> Headers {
    let Value::Object(given) = given else { return Headers::new() };
    let fields = given.fields.borrow();
    let given = fields.iter().filter(|(_, value)| !matches!(value, Value::Undefined));
    given.map(|(name, value)| (name.to_ascii_lowercase(), value.to_text())).collect()
}

pub fn header<'h>(headers: &'h Headers, name: &str) -> Option<&'h str> {
    headers.iter().find(|(known, _)| known == name).map(|(_, value)| value.as_str())
}

fn set_header(headers: &mut Headers, name: &str, value: impl Into<String>) {
    headers.retain(|(known, _)| known != name);
    headers.push((name.to_owned(), value.into()));
}

/// One entry for each header, as the browser wants them.
fn listed(headers: &Headers) -> Vec<Json> {
    let split = headers.iter().flat_map(|(name, value)| value.split('\n').map(move |value| (name, value)));
    split.map(|(name, value)| json!({ "name": name, "value": value })).collect()
}

/// `own` with those that became known later.
fn merged(mut own: Headers, late: Option<&Headers>) -> Headers {
    for (name, value) in late.into_iter().flatten() {
        set_header(&mut own, name, value.as_str());
    }
    own
}

/// What requests and responses have in common: their headers, and those the browser only knows once the message is sent.
fn read_headers(method: &str, own: Headers, late: Option<&Headers>, arguments: &[Value]) -> Value {
    if method == "headers" {
        return web::fields(own);
    }
    let all = merged(own, late);
    match method {
        "allHeaders" => web::fields(all),
        "headersArray" => Value::from_json(&listed(&all).into()),
        "headerValues" => {
            let name = arguments.first().map(Value::to_text).unwrap_or_default();
            let values = all.iter().filter(|(known, _)| known.eq_ignore_ascii_case(&name));
            Value::list(values.flat_map(|(_, value)| value.split('\n')).map(Value::from))
        }
        _ => {
            let name = arguments.first().map(Value::to_text).unwrap_or_default().to_ascii_lowercase();
            header(&all, &name).map_or(Value::Null, Value::from)
        }
    }
}

/// What a test changed about a request it holds.
#[derive(Default, Clone)]
struct Changes {
    url: Option<String>,
    method: Option<String>,
    headers: Option<Headers>,
    body: Option<Vec<u8>>,
}

#[derive(Deserialize)]
struct Sent {
    id: String,
    request: Message,
    #[serde(default)]
    kind: String,
    /// Only known when the request was seen on its way, and not held.
    navigation: Option<bool>,
    /// Nothing for the main one.
    frame: Option<String>,
    /// When it began, by the browser's own clock and by everyone's, in seconds.
    #[serde(default)]
    at: f64,
    #[serde(default)]
    wall: f64,
}

#[derive(Deserialize)]
struct Message {
    url: String,
    method: String,
    headers: Json,
    #[serde(default)]
    body: Vec<String>,
    text: Option<String>,
}

pub struct Request {
    page: Weak<Page>,
    sent: Sent,
    from: Option<Rc<Request>>,
    to: RefCell<Option<Rc<Request>>>,
    response: RefCell<Option<Rc<Response>>>,
    failure: RefCell<Option<String>>,
    /// Settles once the answer is complete, or will never be.
    ended: Promise,
    late: RefCell<Option<Headers>>,
    /// Headers of the answer that came before it.
    early: RefCell<Option<(Headers, Option<usize>)>>,
    changes: RefCell<Changes>,
    /// When it was over, and how much had arrived by then.
    end: Cell<Option<(f64, f64)>>,
}

/// When each part of a request was over, in milliseconds after it began, or -1.
pub struct Timing {
    pub start: f64,
    dns: (f64, f64),
    connect: (f64, f64),
    secure: f64,
    sent: f64,
    received: f64,
    end: f64,
}

impl Timing {
    /// As `request.timing()` tells it.
    fn show(&self) -> Json {
        json!({
            "startTime": self.start, "domainLookupStart": self.dns.0, "domainLookupEnd": self.dns.1,
            "connectStart": self.connect.0, "secureConnectionStart": self.secure, "connectEnd": self.connect.1,
            "requestStart": self.sent, "responseStart": self.received, "responseEnd": self.end,
        })
    }

    /// As archives tell it: how long each part took.
    pub fn describe(&self) -> Json {
        let took = |from: f64, to: f64| if from >= 0.0 && to >= from { to - from } else { -1.0 };
        json!({
            "dns": took(self.dns.0, self.dns.1), "connect": took(self.connect.0, self.connect.1),
            "ssl": took(self.secure, self.connect.1), "send": 0, "wait": took(self.sent, self.received),
            "receive": took(self.received, self.end),
        })
    }

    pub fn total(&self) -> f64 {
        self.end.max(self.received)
    }
}

/// How many bytes went each way.
#[derive(Default)]
pub struct Sizes {
    pub headers: usize,
    pub body: usize,
    pub answer_headers: usize,
    pub answer_body: usize,
}

impl Request {
    fn new(page: Weak<Page>, sent: Sent, from: Option<Rc<Request>>) -> Rc<Self> {
        Rc::new(Self {
            page,
            sent,
            from,
            to: RefCell::default(),
            response: RefCell::default(),
            failure: RefCell::default(),
            ended: Promise::default(),
            late: RefCell::default(),
            early: RefCell::default(),
            changes: RefCell::default(),
            end: Cell::default(),
        })
    }

    pub fn is_navigation(&self) -> bool {
        self.sent.navigation.unwrap_or(self.sent.kind == "document")
    }

    pub fn is_in_frame(&self) -> bool {
        self.sent.frame.is_some()
    }

    /// Milliseconds since 1970.
    pub fn began(&self) -> f64 {
        self.sent.wall * 1000.0
    }

    pub fn failed(&self) -> Option<String> {
        self.failure.borrow().clone()
    }

    /// Its headers with those the browser added on the way.
    pub fn sent_headers(&self) -> Headers {
        merged(self.headers(), self.late.borrow().as_ref())
    }

    /// The answer, once there is one.
    pub fn answered(&self) -> Option<Rc<Response>> {
        self.response.borrow().clone()
    }

    pub fn timing(&self) -> Timing {
        let received = self.answered().map(|answer| answer.received.timing.clone()).unwrap_or_default();
        let at = |name: &str| received[name].as_f64().filter(|at| *at >= 0.0).unwrap_or(-1.0);
        // The browser counts from when it turned to the request.
        let base = received["requestTime"].as_f64().filter(|base| *base > 0.0).unwrap_or(self.sent.at);
        Timing {
            start: (base - self.sent.at + self.sent.wall) * 1000.0,
            dns: (at("dnsStart"), at("dnsEnd")),
            connect: (at("connectStart"), at("connectEnd")),
            secure: at("sslStart"),
            sent: at("sendStart"),
            received: at("receiveHeadersEnd"),
            end: self.end.get().map_or(-1.0, |(end, _)| ((end - base) * 1000.0).max(0.0)),
        }
    }

    pub fn sizes(&self) -> Sizes {
        let lines = |headers: &Headers| headers.iter().map(|(name, value)| name.len() + value.len() + 4).sum::<usize>() + 2;
        let path = Url::parse(&self.url()).map_or(0, |url| url[url::Position::BeforePath..].len());
        let mut sizes = Sizes {
            headers: self.method().len() + path + " HTTP/1.1\r\n".len() + 1 + lines(&self.sent_headers()),
            body: self.body().map_or(0, |body| body.len()),
            ..Sizes::default()
        };
        if let Some(answer) = self.answered() {
            let own = "HTTP/1.1 200 \r\n".len() + answer.received.status_text.len() + lines(&answer.received_headers());
            sizes.answer_headers = answer.size.get().unwrap_or(own);
            let all = self.end.get().map_or(0.0, |(_, length)| length.max(0.0)) as usize;
            sizes.answer_body = all.saturating_sub(sizes.answer_headers);
        }
        sizes
    }

    /// The answer, once it has arrived as a whole.
    pub async fn answer(&self) -> Option<Rc<Response>> {
        self.ended.wait().await.ok()?;
        self.answered()
    }

    pub fn url(&self) -> String {
        self.changes.borrow().url.clone().unwrap_or_else(|| self.sent.request.url.clone())
    }

    pub fn method(&self) -> String {
        self.changes.borrow().method.clone().unwrap_or_else(|| self.sent.request.method.clone())
    }

    pub fn headers(&self) -> Headers {
        self.changes.borrow().headers.clone().unwrap_or_else(|| headers_of(&self.sent.request.headers))
    }

    pub fn body(&self) -> Option<Vec<u8>> {
        if let Some(body) = &self.changes.borrow().body {
            return Some(body.clone());
        }
        let Message { body, text, .. } = &self.sent.request;
        if body.is_empty() {
            return text.as_ref().map(|text| text.clone().into_bytes());
        }
        Some(body.iter().flat_map(|piece| web::from_base64(piece)).collect())
    }

    pub fn resource_type(&self) -> &str {
        match &*self.sent.kind {
            "cspviolationreport" => "cspreport",
            "signedexchange" | "fedcm" | "prefetch" | "" => "other",
            known => known,
        }
    }

    fn data(&self) -> Flow<Value> {
        let body = self.body().filter(|body| !body.is_empty());
        let Some(body) = body else { return Ok(Value::Null) };
        if header(&self.headers(), "content-type").is_some_and(|kind| kind.contains("application/x-www-form-urlencoded")) {
            let text = String::from_utf8_lossy(&body).into_owned();
            return Ok(web::fields(Query::read(&text.into())?));
        }
        Value::parse(&body)
            .map_err(|_| Stop::error(format!("POST data is not a valid JSON object: {}", String::from_utf8_lossy(&body))))
    }
}

fn host_or_null<T: Host>(host: Option<&Rc<T>>) -> Value {
    host.map_or(Value::Null, |host| Value::Host(Rc::clone(host) as Rc<dyn Host>))
}

impl Host for Request {
    fn kind(&self) -> &'static str {
        "request"
    }

    fn call(self: Rc<Self>, _: Rc<World>, method: Name, arguments: Vec<Value>) -> Local<Flow<Value>> {
        Box::pin(async move {
            Ok(match &*method {
                "url" => self.url().into(),
                "method" => self.method().into(),
                "resourceType" => self.resource_type().into(),
                "isNavigationRequest" => self.is_navigation().into(),
                "timing" => Value::from_json(&self.timing().show()),
                "serviceWorker" => Value::Null,
                "existingResponse" => host_or_null(self.response.borrow().as_ref()),
                "sizes" => {
                    self.ended.wait().await?;
                    let Sizes { headers, body, answer_headers, answer_body } = self.sizes();
                    Value::from_json(&json!({
                        "requestBodySize": body, "requestHeadersSize": headers,
                        "responseBodySize": answer_body, "responseHeadersSize": answer_headers,
                    }))
                }
                "postData" => self.body().map_or(Value::Null, |body| String::from_utf8_lossy(&body).into_owned().into()),
                "postDataBuffer" => self.body().map_or(Value::Null, Bytes::value),
                "postDataJSON" => self.data()?,
                "frame" => match self.page.upgrade() {
                    Some(page) => Value::Host(Frame::of(&page, self.sent.frame.as_deref())),
                    None => return Err(Stop::error("request.frame(): the page is closed")),
                },
                "redirectedFrom" => host_or_null(self.from.as_ref()),
                "redirectedTo" => host_or_null(self.to.borrow().as_ref()),
                "failure" => match &*self.failure.borrow() {
                    Some(failure) => web::fields([("errorText".to_owned(), failure.clone())]),
                    None => Value::Null,
                },
                "headers" => read_headers(&method, self.headers(), None, &arguments),
                "allHeaders" | "headersArray" | "headerValue" if self.sent.navigation.is_some() => {
                    self.ended.wait().await?;
                    read_headers(&method, self.headers(), self.late.borrow().as_ref(), &arguments)
                }
                "response" if self.sent.navigation.is_some() => {
                    if self.response.borrow().is_none() {
                        self.ended.wait().await?;
                    }
                    host_or_null(self.response.borrow().as_ref())
                }
                _ => return Err(Stop::gap(format_args!("request.{method}()"))),
            })
        })
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Received {
    url: String,
    status: u16,
    status_text: String,
    headers: Json,
    #[serde(default)]
    from_service_worker: bool,
    #[serde(default)]
    timing: Json,
    #[serde(rename = "remoteIPAddress")]
    address: Option<String>,
    #[serde(rename = "remotePort")]
    port: Option<u32>,
    protocol: Option<String>,
    #[serde(default)]
    security_details: Json,
}

pub struct Response {
    request: Rc<Request>,
    received: Received,
    late: RefCell<Option<Headers>>,
    /// How long its headers were on the way.
    size: Cell<Option<usize>>,
}

impl Response {
    pub fn received_headers(&self) -> Headers {
        merged(headers_of(&self.received.headers), self.late.borrow().as_ref())
    }

    pub fn status(&self) -> u16 {
        self.received.status
    }

    pub fn status_text(&self) -> &str {
        &self.received.status_text
    }

    pub fn version(&self) -> String {
        match self.received.protocol.as_deref() {
            Some("h2") => "HTTP/2.0".to_owned(),
            Some("h3") => "HTTP/3.0".to_owned(),
            Some(known) => known.to_uppercase(),
            None => "HTTP/1.1".to_owned(),
        }
    }

    /// The address and the port that it came from.
    pub fn server(&self) -> (Option<&str>, Option<u32>) {
        (self.received.address.as_deref(), self.received.port)
    }

    /// Who the server says it is.
    fn security(&self) -> Value {
        let known = &self.received.security_details;
        let fields = ["issuer", "protocol", "subjectName", "validFrom", "validTo"];
        let fields = fields.into_iter().filter_map(|name| Some((name.into(), Value::from_json(known.get(name)?))));
        Value::object(fields.collect())
    }

    /// The body, for a test that asks for it.
    pub async fn body(&self, world: &World) -> Flow<Vec<u8>> {
        self.read(world, true).await
    }

    /// The body, for what records the test. The test did not ask, so this is none of its steps.
    pub async fn body_to_record(&self, world: &World) -> Flow<Vec<u8>> {
        self.read(world, false).await
    }

    async fn read(&self, world: &World, is_step: bool) -> Flow<Vec<u8>> {
        #[derive(Deserialize)]
        struct Body {
            body: String,
            encoded: bool,
        }
        self.request.ended.wait().await?;
        if let Some(failure) = &*self.request.failure.borrow() {
            return Err(Stop::error(format!("the response failed: {failure}")));
        }
        if self.request.to.borrow().is_some() {
            return Err(Stop::error("Response body is unavailable for redirect responses"));
        }
        let page = self.request.page.upgrade().ok_or_else(|| Stop::error("the page of this response is closed"))?;
        let Body { body, encoded } = page.read_response(world, &self.request.sent.id, is_step).await?;
        Ok(if encoded { web::from_base64(&body) } else { body.into_bytes() })
    }
}

impl Host for Response {
    fn kind(&self) -> &'static str {
        "response"
    }

    fn call(self: Rc<Self>, world: Rc<World>, method: Name, arguments: Vec<Value>) -> Local<Flow<Value>> {
        Box::pin(async move {
            Ok(match &*method {
                "request" => host_or_null(Some(&self.request)),
                "frame" => return Rc::clone(&self.request).call(world, method, arguments).await,
                "url" => self.received.url.as_str().into(),
                "status" => f64::from(self.received.status).into(),
                "statusText" => self.received.status_text.as_str().into(),
                "ok" => (200..300).contains(&self.received.status).into(),
                "httpVersion" => self.version().into(),
                "serverAddr" => {
                    self.request.ended.wait().await?;
                    let (address, port) = self.server();
                    let place = address.map(|address| json!({ "ipAddress": address, "port": port }));
                    place.map_or(Value::Null, |place| Value::from_json(&place))
                }
                "securityDetails" => {
                    self.request.ended.wait().await?;
                    self.security()
                }
                "fromServiceWorker" => self.received.from_service_worker.into(),
                "finished" => {
                    self.request.ended.wait().await?;
                    let failure = self.request.failure.borrow();
                    failure.as_ref().map_or(Value::Null, |failure| super::builtins::error("Error", failure))
                }
                "body" => Bytes::value(self.body(&world).await?),
                "text" => String::from_utf8_lossy(&self.body(&world).await?).into_owned().into(),
                "json" => Value::parse(&self.body(&world).await?)?,
                "headers" => read_headers(&method, headers_of(&self.received.headers), None, &arguments),
                "allHeaders" | "headersArray" | "headerValue" | "headerValues" => {
                    self.request.ended.wait().await?;
                    read_headers(&method, headers_of(&self.received.headers), self.late.borrow().as_ref(), &arguments)
                }
                _ => return Err(Stop::gap(format_args!("response.{method}()"))),
            })
        })
    }
}

/// Follows the requests of a page, and tells of them as they go on.
#[derive(Default)]
pub struct Traffic {
    /// The last request with each id: a redirect keeps it.
    requests: RefCell<HashMap<String, Rc<Request>>>,
    /// The last document each frame asked for.
    documents: RefCell<HashMap<Option<String>, Rc<Request>>>,
}

impl Drop for Traffic {
    /// Requests and their answers know each other.
    fn drop(&mut self) {
        self.documents.take();
        for request in self.requests.take().into_values() {
            let mut request = Some(request);
            while let Some(here) = request {
                here.response.take();
                here.to.take();
                request = here.from.clone();
            }
        }
    }
}

impl Traffic {
    pub fn forget_document(&self, frame: Option<&String>) {
        self.documents.borrow_mut().remove(&frame.cloned());
    }

    /// The answer that brought the document of `frame`, or `null` if none was asked for since it was forgotten.
    pub async fn document(&self, frame: Option<&String>) -> Flow<Value> {
        let Some(request) = self.documents.borrow().get(&frame.cloned()).cloned() else { return Ok(Value::Null) };
        if request.response.borrow().is_none() {
            request.ended.wait().await?;
        }
        Ok(host_or_null(request.response.borrow().as_ref()))
    }

    /// Takes in an event of the network, and answers with what to tell of it.
    pub fn hear(&self, page: &Rc<Page>, event: &str, data: &Json) -> Vec<(&'static str, Value)> {
        let mut told = Vec::new();
        let id = data["id"].as_str().unwrap_or_default();
        let known = self.requests.borrow().get(id).cloned();
        if event == "request" {
            let Ok(sent) = Sent::deserialize(data) else { return told };
            let before = known.filter(|_| !data["redirected"].is_null());
            if let Some(before) = &before {
                respond(before, &data["redirected"], &mut told);
            }
            let request = Request::new(Rc::downgrade(page), sent, before.clone());
            if let Some(before) = before {
                *before.to.borrow_mut() = Some(Rc::clone(&request));
                end(&before, None, &mut told);
            }
            self.requests.borrow_mut().insert(id.to_owned(), Rc::clone(&request));
            if request.sent.navigation == Some(true) {
                self.documents.borrow_mut().insert(request.sent.frame.clone(), Rc::clone(&request));
            }
            told.push(("request", Value::Host(request)));
            return told;
        }
        // It may have begun before anyone listened.
        let Some(request) = known else { return told };
        match event {
            "response" => respond(&request, &data["response"], &mut told),
            "headers" => {
                let headers = Some(headers_of(&data["headers"]));
                let size = data["size"].as_u64().and_then(|size| usize::try_from(size).ok());
                let response = request.response.borrow().clone();
                match (data["of"].as_str(), response) {
                    (Some("request"), _) => *request.late.borrow_mut() = headers,
                    (_, Some(response)) => {
                        *response.late.borrow_mut() = headers;
                        response.size.set(size);
                    }
                    (_, None) => *request.early.borrow_mut() = headers.map(|headers| (headers, size)),
                }
            }
            "request_ended" => {
                let number = |name: &str| data[name].as_f64().unwrap_or_default();
                request.end.set(Some((number("at"), number("length"))));
                end(&request, data["error"].as_str(), &mut told);
            }
            _ => {}
        }
        told
    }
}

fn respond(request: &Rc<Request>, received: &Json, told: &mut Vec<(&'static str, Value)>) {
    let Ok(received) = Received::deserialize(received) else { return };
    let (late, size) = request.early.take().unzip();
    let (late, size) = (RefCell::new(late), Cell::new(size.flatten()));
    let response = Rc::new(Response { request: Rc::clone(request), received, late, size });
    *request.response.borrow_mut() = Some(Rc::clone(&response));
    told.push(("response", Value::Host(response)));
}

fn end(request: &Rc<Request>, error: Option<&str>, told: &mut Vec<(&'static str, Value)>) {
    *request.failure.borrow_mut() = error.map(ToOwned::to_owned);
    request.ended.settle(Ok(Value::Undefined));
    told.push((if error.is_some() { "requestfailed" } else { "requestfinished" }, Value::Host(Rc::clone(request) as _)));
}

// --- routes ---

/// Why a request fails, by the name a test gives it.
const ABORT_REASONS: &[(&str, &str)] = &[
    ("aborted", "Aborted"),
    ("accessdenied", "AccessDenied"),
    ("addressunreachable", "AddressUnreachable"),
    ("blockedbyclient", "BlockedByClient"),
    ("blockedbyresponse", "BlockedByResponse"),
    ("connectionaborted", "ConnectionAborted"),
    ("connectionclosed", "ConnectionClosed"),
    ("connectionfailed", "ConnectionFailed"),
    ("connectionrefused", "ConnectionRefused"),
    ("connectionreset", "ConnectionReset"),
    ("failed", "Failed"),
    ("internetdisconnected", "InternetDisconnected"),
    ("namenotresolved", "NameNotResolved"),
    ("timedout", "TimedOut"),
];

/// The type of a file, going by its name.
pub fn type_of(path: &Path) -> &'static str {
    let extension = path.extension().map(|extension| extension.to_ascii_lowercase());
    match extension.as_ref().and_then(|extension| extension.to_str()).unwrap_or_default() {
        "css" => "text/css",
        "gif" => "image/gif",
        "html" => "text/html",
        "jpeg" | "jpg" => "image/jpeg",
        "js" | "mjs" => "text/javascript",
        "json" => "application/json",
        "pdf" => "application/pdf",
        "png" => "image/png",
        "svg" => "image/svg+xml",
        "txt" => "text/plain",
        "wasm" => "application/wasm",
        "webp" => "image/webp",
        "woff2" => "font/woff2",
        "xml" => "application/xml",
        _ => "application/octet-stream",
    }
}

/// A held request, until the test decides about it.
struct Route {
    request: Rc<Request>,
    /// Hears whether whoever has the route decided, or left it to the next one.
    turn: RefCell<Option<oneshot::Sender<bool>>>,
}

impl Route {
    /// Lets `handler` decide.
    async fn offer(self: &Rc<Self>, world: &Rc<World>, handler: &Value) -> Flow<bool> {
        let (sender, turn) = oneshot::channel();
        *self.turn.borrow_mut() = Some(sender);
        let given = vec![Value::Host(Rc::clone(self) as _), Value::Host(Rc::clone(&self.request) as _)];
        let turn = async { turn.await.map_err(|_| Stop::error("nobody decided about a route")) };
        let ((), decided) = tokio::try_join!(async { call_and_wait(world, handler, given).await.map(drop) }, turn)?;
        Ok(decided)
    }

    async fn decide(&self, world: &World, decided: bool, decision: Option<Json>) -> Flow<()> {
        let turn = self.turn.borrow_mut().take().ok_or_else(|| Stop::error("Route is already handled!"))?;
        let outcome = match (decision, self.request.page.upgrade()) {
            (Some(decision), Some(page)) => {
                let decision = json!({ "id": self.request.sent.id, "decision": decision });
                page.tell_plugin(world, "decide_request", decision).await.map(drop)
            }
            _ => Ok(()),
        };
        let _ = turn.send(decided);
        outcome
    }

    fn change(&self, given: &Value) {
        let mut changes = self.request.changes.borrow_mut();
        if let Some(url) = Some(given.field("url")).filter(|url| !url.is_nothing()) {
            changes.url = Some(url.to_text());
        }
        if let Some(method) = given.field("method").as_text() {
            changes.method = Some(method.to_string());
        }
        if let headers @ Value::Object(_) = given.field("headers") {
            changes.headers = Some(given_headers(&headers));
        }
        match given.field("postData") {
            Value::Undefined => {}
            data => changes.body = Some(content_of(&data)),
        }
    }

    async fn go_on(&self, world: &World) -> Flow<()> {
        let Changes { url, method, headers, body } = self.request.changes.borrow().clone();
        let mut changes = serde_json::Map::new();
        let mut set = |name: &str, value: Option<Json>| value.map(|value| changes.insert(name.to_owned(), value));
        set("url", url.map(Json::from));
        set("method", method.map(Json::from));
        set("headers", headers.map(|headers| listed(&headers).into()));
        set("postData", body.map(|body| web::to_base64(&body).into()));
        self.decide(world, true, Some(json!({ "continue": changes }))).await
    }

    async fn fetch(&self, world: &Rc<World>, given: &Value) -> Flow<Value> {
        let page = self.request.page.upgrade().ok_or_else(|| Stop::error("route.fetch(): the page is closed"))?;
        let mut options = match given {
            Value::Object(given) => given.fields.borrow().clone(),
            _ => Fields::default(),
        };
        let or = |given: Option<Value>, own: Value| given.filter(|given| !given.is_nothing()).unwrap_or(own);
        let url = or(options.shift_remove("url"), self.request.url().into());
        let method = or(options.shift_remove("method"), self.request.method().into());
        let headers = or(options.shift_remove("headers"), web::fields(self.request.headers()));
        let own = self.request.body().map_or(Value::Undefined, Bytes::value);
        let data = or(options.shift_remove("postData"), own);
        options.extend([(Name::from("method"), method), ("headers".into(), headers), ("data".into(), data)]);
        let Some(Value::Host(requests)) = page.get("request") else { return Err(Stop::gap("route.fetch()")) };
        requests.call(Rc::clone(world), "fetch".into(), vec![url, Value::object(options)]).await
    }

    async fn fulfill(&self, world: &Rc<World>, given: &Value) -> Flow<()> {
        let [json, body, path] = ["json", "body", "path"].map(|name| given.field(name));
        if !matches!(json, Value::Undefined) && !matches!(body, Value::Undefined) {
            return Err(Stop::error("Can specify either body or json parameters"));
        }
        let response = match given.field("response") {
            Value::Host(response) => Some(response),
            _ => None,
        };
        let ask = async |method: &str| match &response {
            Some(response) => Rc::clone(response).call(Rc::clone(world), method.into(), Vec::new()).await,
            None => Ok(Value::Undefined),
        };
        let status = given.field("status").as_number().or(ask("status").await?.as_number()).unwrap_or(200.0);
        let mut headers = match given.field("headers") {
            Value::Undefined => given_headers(&ask("headers").await?),
            headers => given_headers(&headers),
        };
        let mut implied = None;
        let content = if !matches!(json, Value::Undefined) {
            implied = Some("application/json");
            json.to_json().unwrap_or_default().to_string().into_bytes()
        } else if let Some(path) = path.as_text() {
            let path = world.directory.join(&**path);
            implied = Some(type_of(&path));
            fs::read(&path).map_err(|error| Stop::error(format!("route.fulfill(): {}: {error}", path.display())))?
        } else if let Value::Undefined = body {
            ask("body").await?.as_host::<Bytes>().map(|bytes| bytes.content().clone()).unwrap_or_default()
        } else {
            content_of(&body)
        };
        if let Some(kind) = implied.filter(|_| header(&headers, "content-type").is_none()) {
            set_header(&mut headers, "content-type", kind);
        }
        if let Some(kind) = given.field("contentType").as_text() {
            set_header(&mut headers, "content-type", &**kind);
        }
        if response.is_some() {
            // The body is no longer packed.
            headers.retain(|(name, _)| name != "content-encoding");
        }
        set_header(&mut headers, "content-length", content.len().to_string());
        self.allow_origin(&mut headers);
        let status = Value::Number(status).to_json();
        let answer = json!({ "responseCode": status, "responseHeaders": listed(&headers), "body": web::to_base64(&content) });
        self.decide(world, true, Some(json!({ "fulfill": answer }))).await
    }

    /// Whoever answers for another origin means the page to be able to read it.
    fn allow_origin(&self, headers: &mut Headers) {
        let asking = self.request.headers();
        let Some(origin) = header(&asking, "origin") else { return };
        let own = Url::parse(&self.request.url()).map(|url| url.origin().ascii_serialization());
        if header(headers, "access-control-allow-origin").is_some() || own.is_ok_and(|own| own == origin) {
            return;
        }
        set_header(headers, "access-control-allow-origin", origin);
        set_header(headers, "access-control-allow-credentials", "true");
        set_header(headers, "vary", "Origin");
    }

    /// The browser asks before some requests to other origins; a server that is not there cannot allow them.
    fn preflight(&self) -> Option<Json> {
        let headers = self.request.headers();
        let origin = header(&headers, "origin").filter(|_| self.request.method() == "OPTIONS")?;
        let method = header(&headers, "access-control-request-method")?;
        let mut answer = vec![
            ("access-control-allow-origin".to_owned(), origin.to_owned()),
            ("access-control-allow-methods".to_owned(), method.to_owned()),
            ("access-control-allow-credentials".to_owned(), "true".to_owned()),
        ];
        if let Some(asked) = header(&headers, "access-control-request-headers") {
            answer.push(("access-control-allow-headers".to_owned(), asked.to_owned()));
        }
        Some(json!({ "fulfill": { "responseCode": 204, "responseHeaders": listed(&answer), "body": "" } }))
    }
}

/// The bytes of what a test sends: a text, a buffer, or anything else as JSON.
fn content_of(value: &Value) -> Vec<u8> {
    match (value, value.as_host::<Bytes>()) {
        (_, Some(bytes)) => bytes.content().clone(),
        (Value::Text(text), _) => text.as_bytes().to_vec(),
        (other, _) => other.to_json().unwrap_or_default().to_string().into_bytes(),
    }
}

impl Host for Route {
    fn kind(&self) -> &'static str {
        "route"
    }

    fn call(self: Rc<Self>, world: Rc<World>, method: Name, arguments: Vec<Value>) -> Local<Flow<Value>> {
        Box::pin(async move {
            let first = arguments.into_iter().next().unwrap_or_default();
            match &*method {
                "request" => return Ok(Value::Host(Rc::clone(&self.request) as _)),
                "fetch" => return self.fetch(&world, &first).await,
                "fulfill" => self.fulfill(&world, &first).await?,
                "continue" => {
                    self.change(&first);
                    self.go_on(&world).await?;
                }
                "fallback" => {
                    self.change(&first);
                    self.decide(&world, false, None).await?;
                }
                "abort" => {
                    let code = first.as_text().map_or("failed", |code| code);
                    let reason = ABORT_REASONS.iter().find(|(name, _)| *name == code);
                    let (_, reason) =
                        reason.ok_or_else(|| Stop::error(format!("unknown error code \"{code}\" for route.abort()")))?;
                    self.decide(&world, true, Some(json!({ "abort": { "reason": reason } }))).await?;
                }
                _ => return Err(Stop::gap(format_args!("route.{method}()"))),
            }
            Ok(Value::Undefined)
        })
    }
}

/// Which addresses a test means: an exact one, a pattern, or whatever a function says yes to.
pub async fn is_meant(world: &Rc<World>, wanted: &Value, url: &str) -> Flow<bool> {
    match wanted {
        Value::Text(wanted) => Ok(&**wanted == url),
        Value::Regex(regex) => Ok(regex.matches(url)),
        function if function.is_function() => {
            let address = Address::value(Address::parse(&url.into(), &Value::Undefined)?);
            Ok(call_and_wait(world, function, vec![address]).await?.is_true())
        }
        _ => Err(Stop::type_error("expected an address, a pattern or a function")),
    }
}

struct Rule {
    /// As the test wrote it.
    url: Value,
    wanted: Value,
    handler: Value,
    left: Cell<Option<usize>>,
    blame: Blame,
    /// How many requests its handler still thinks about.
    working: watch::Sender<usize>,
    /// Whether `unrouteAll` asked to ignore what goes wrong in it.
    is_forgiven: Cell<bool>,
}

impl Rule {
    async fn offer(&self, world: &Rc<World>, route: &Rc<Route>) -> Flow<bool> {
        self.working.send_modify(|working| *working += 1);
        let decided = route.offer(world, &self.handler).await;
        self.working.send_modify(|working| *working -= 1);
        if self.is_forgiven.get() { Ok(decided.unwrap_or(false)) } else { decided }
    }
}

/// The routes of a page or a context, the latest first.
#[derive(Default)]
pub struct Routes(RefCell<Vec<Rc<Rule>>>);

impl Routes {
    pub fn add(&self, world: &World, url: Value, wanted: Value, handler: Value, times: Option<usize>) {
        let rule = Rule {
            url,
            wanted,
            handler,
            left: Cell::new(times),
            blame: Blame::now(world),
            working: watch::Sender::default(),
            is_forgiven: Cell::default(),
        };
        self.0.borrow_mut().insert(0, Rc::new(rule));
    }

    pub fn remove(&self, url: &Value, handler: &Value) {
        let is_same_url = |known: &Value| match (known, url) {
            (Value::Text(_) | Value::Regex(_), Value::Text(_) | Value::Regex(_)) => known.to_text() == url.to_text(),
            _ => known.is_identical(url),
        };
        let is_it = |rule: &Rule| is_same_url(&rule.url) && (handler.is_nothing() || rule.handler.is_identical(handler));
        self.0.borrow_mut().retain(|rule| !is_it(rule));
    }

    pub fn clear(&self) {
        self.0.borrow_mut().clear();
    }

    /// `unrouteAll`: what becomes of the handlers that still think about a request.
    pub async fn clear_as(&self, behavior: &Value) {
        let rules = self.0.take();
        match behavior.as_text().map(|text| &**text) {
            None | Some("default") => {}
            Some("ignoreErrors") => rules.iter().for_each(|rule| rule.is_forgiven.set(true)),
            Some(_) => {
                for rule in rules {
                    let _ = rule.working.subscribe().wait_for(|working| *working == 0).await;
                }
            }
        }
    }

    pub fn patterns(&self) -> Vec<String> {
        self.0.borrow().iter().map(|rule| hold_pattern(&rule.url)).collect()
    }
}

/// The browser's own patterns are simpler: this one matches at least what `url` does, and saves asking about the rest.
fn hold_pattern(url: &Value) -> String {
    let Value::Text(url) = url else { return "*".to_owned() };
    let mut simple = String::new();
    let mut rest = &**url;
    while let Some(character) = rest.chars().next() {
        rest = &rest[character.len_utf8()..];
        match character {
            '\\' | '?' => simple.extend(['\\', character]),
            '{' if rest.contains('}') => {
                rest = rest.split_once('}').map_or("", |(_, rest)| rest);
                simple.push('*');
            }
            '*' => {
                rest = rest.trim_start_matches('*');
                rest = rest.strip_prefix('/').unwrap_or(rest);
                simple.push('*');
            }
            other => simple.push(other),
        }
    }
    let mut end = &*simple;
    while let Some(shorter) = ["../", "./", "/"].iter().find_map(|start| end.strip_prefix(start)) {
        end = shorter;
    }
    let is_whole = url.starts_with("http:") || url.starts_with("https:") || url.starts_with('*');
    format!("{}{end}*", if is_whole { "" } else { "*" })
}

/// Lets the routes that match a held request decide about it, those of the page before those of its context.
pub fn handle(world: &Rc<World>, page: &Rc<Page>, data: &Json) {
    let Ok(sent) = Sent::deserialize(data) else { return };
    let route = Rc::new(Route { request: Request::new(Rc::downgrade(page), sent, None), turn: RefCell::default() });
    let (world, page) = (Rc::clone(world), Rc::clone(page));
    steps::spawn(async move {
        if let Some(answer) = route.preflight() {
            *route.turn.borrow_mut() = Some(oneshot::channel().0);
            // When this fails the page is gone, and so is the request.
            let _ = route.decide(&world, true, Some(answer)).await;
            return;
        }
        let rules: Vec<_> = page.routes().into_iter().flat_map(|routes| routes.0.borrow().clone()).collect();
        for rule in rules {
            let outcome = async {
                if rule.left.get() == Some(0)
                    || rule.is_forgiven.get()
                    || !is_meant(&world, &rule.wanted, &route.request.url()).await?
                {
                    return Ok(false);
                }
                rule.left.set(rule.left.get().map(|left| left.saturating_sub(1)));
                rule.offer(&world, &route).await
            };
            match outcome.await {
                Ok(false) => {}
                Ok(true) => return,
                Err(stop) => return rule.blame.take(Err(stop)),
            }
        }
        *route.turn.borrow_mut() = Some(oneshot::channel().0);
        let _ = route.go_on(&world).await;
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn holds_at_least_what_a_test_means() {
        let hold = |url: &str| hold_pattern(&url.into());
        assert_eq!(hold("**/api/*.{js,css}"), "*api/*.**");
        assert_eq!(hold("/api/echo?from=*"), "*api/echo\\?from=**");
        assert_eq!(hold("http://a.test/**"), "http://a.test/**");
        assert_eq!(hold("./x"), "*x*");
    }
}
