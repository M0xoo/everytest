//! API requests: `request`, `page.request`, and `playwright.request.newContext()`.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    fs,
    io::Read,
    rc::Rc,
    time::Duration,
};

use everytest_language::Name;
use everytest_protocol::phase;
#[cfg(target_os = "linux")]
use reqwest::Certificate;
use reqwest::{Client, Method, NoProxy, redirect::Policy};
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::time::{sleep, timeout};
use url::Url;

use super::{
    World,
    bridge::{Remote, only_local, read},
    browser::Context,
    journal::perform,
    steps::{record, spend},
    value::{Fields, Flow, Host, Local, Stop, Value},
    web::{self, Bytes, Query},
};

// --- cookies ---

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Cookie {
    pub name: String,
    pub value: String,
    #[serde(default)]
    pub domain: String,
    #[serde(default = "root")]
    pub path: String,
    /// Seconds since 1970; -1 for the end of the session.
    #[serde(default = "never")]
    pub expires: f64,
    #[serde(default)]
    pub http_only: bool,
    #[serde(default)]
    pub secure: bool,
    #[serde(default = "lax")]
    pub same_site: String,
}

fn root() -> String {
    "/".to_owned()
}

fn never() -> f64 {
    -1.0
}

fn lax() -> String {
    "Lax".to_owned()
}

fn is_in_domain(host: &str, domain: &str) -> bool {
    match domain.strip_prefix('.') {
        Some(bare) => host == bare || host.ends_with(domain),
        None => host == domain,
    }
}

impl Cookie {
    pub fn is_sent_to(&self, url: &Url) -> bool {
        let host = url.host_str().unwrap_or_default();
        let is_local = host == "localhost" || host.ends_with(".localhost") || host == "127.0.0.1" || host == "[::1]";
        let under = format!("{}/", self.path.trim_end_matches('/'));
        is_in_domain(host, &self.domain)
            && format!("{}/", url.path()).starts_with(&under)
            && (!self.secure || url.scheme() == "https" || is_local)
    }

    /// A `Set-Cookie` header as a browser at `url` would store it, or nothing when it would refuse.
    fn parse(header: &str, url: &Url) -> Option<Self> {
        let mut parts = header.split(';').map(str::trim);
        let (name, value) = parts.next()?.split_once('=').filter(|(name, _)| !name.trim().is_empty())?;
        let host = url.host_str().unwrap_or_default();
        let folder = url.path().rfind('/').map_or("", |end| &url.path()[..end]);
        let mut cookie = Self {
            name: name.trim().to_owned(),
            value: value.trim().to_owned(),
            domain: host.to_owned(),
            path: if folder.is_empty() { root() } else { folder.to_owned() },
            expires: never(),
            http_only: false,
            secure: false,
            same_site: lax(),
        };
        let mut age = None;
        for attribute in parts {
            let (name, value) = attribute.split_once('=').unwrap_or((attribute, ""));
            let value = value.trim();
            match name.trim().to_ascii_lowercase().as_str() {
                "domain" => {
                    let domain = value.trim_start_matches('.').to_ascii_lowercase();
                    let is_address = domain.parse::<std::net::IpAddr>().is_ok() && domain == host;
                    if !domain.is_empty() && !is_address {
                        cookie.domain = format!(".{domain}");
                    }
                }
                "path" if value.starts_with('/') => value.clone_into(&mut cookie.path),
                "expires" => {
                    if let Ok(time) = httpdate::parse_http_date(value) {
                        cookie.expires = time.duration_since(std::time::UNIX_EPOCH).map_or(0.0, |since| since.as_secs_f64());
                    }
                }
                "max-age" => age = value.parse::<f64>().ok().or(age),
                "httponly" => cookie.http_only = true,
                "secure" => cookie.secure = true,
                "samesite" => {
                    cookie.same_site = match value.to_ascii_lowercase().as_str() {
                        "strict" => "Strict".to_owned(),
                        "none" => "None".to_owned(),
                        _ => lax(),
                    }
                }
                _ => {}
            }
        }
        if let Some(age) = age {
            cookie.expires = if age > 0.0 { seconds() + age } else { 0.0 };
        }
        is_in_domain(host, &cookie.domain).then_some(cookie)
    }
}

fn seconds() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs_f64()
}

/// Where the cookies of a request context are.
pub enum Jar {
    Own(RefCell<Vec<Cookie>>),
    /// Those of the pages of a browser context.
    Browser(Rc<Context>),
}

impl Jar {
    /// How a request introduces itself: as the browser it belongs to, or as us.
    async fn user_agent(&self, world: &World) -> Flow<String> {
        match self {
            Self::Own(_) => Ok("EveryTest".to_owned()),
            Self::Browser(context) => context.user_agent(world).await,
        }
    }

    async fn read(&self, world: &World) -> Flow<Vec<Cookie>> {
        match self {
            Self::Own(cookies) => {
                cookies.borrow_mut().retain(|cookie| cookie.expires < 0.0 || cookie.expires > seconds());
                Ok(cookies.borrow().clone())
            }
            Self::Browser(context) => context.read_cookies(world).await,
        }
    }

    async fn write(&self, world: &World, cookie: Cookie) {
        match self {
            Self::Own(cookies) => {
                let mut cookies = cookies.borrow_mut();
                cookies.retain(|other| (&other.name, &other.domain, &other.path) != (&cookie.name, &cookie.domain, &cookie.path));
                cookies.push(cookie);
            }
            // A browser drops a cookie it does not accept without a word.
            Self::Browser(context) => context.write_cookie(world, &cookie).await,
        }
    }
}

// --- sending ---

/// How long a connection may wait for its next request. Servers of Node close it after 5 seconds, and a request that is sent
/// just then is lost.
const IDLE: Duration = Duration::from_secs(4);
/// How much sooner than a server says a connection is not used any more, as in Node.
const SPARE: Duration = Duration::from_secs(1);
/// How long to wait before a request is sent for the second time. It doubles each time after that.
const BACKOFF: Duration = Duration::from_millis(250);

/// The connections of a worker, which its requests share.
#[derive(Default)]
pub struct Clients {
    known: RefCell<HashMap<(bool, bool, String, Duration), Client>>,
    /// How long a connection to a server may wait, by its origin, if that is shorter than usual.
    idle: RefCell<HashMap<String, Duration>>,
}

impl Clients {
    fn get(&self, url: &Url, is_trusting: bool, proxy: &Value) -> Flow<Client> {
        let failed = |error: reqwest::Error| Stop::error(format!("cannot send requests: {error}"));
        // The certificates of the system are many files, which nobody asks for on the way to a plain address.
        let is_plain = url.scheme() == "http" && proxy.is_nothing();
        let idle = self.idle.borrow().get(&url.origin().ascii_serialization()).copied().unwrap_or(IDLE);
        let key = (is_plain, is_trusting, proxy.show(), idle);
        if let Some(client) = self.known.borrow().get(&key) {
            return Ok(client.clone());
        }
        let make = || {
            let mut client =
                Client::builder().redirect(Policy::none()).no_proxy().http1_only().tls_danger_accept_invalid_certs(is_trusting);
            // Zero would be forever.
            client = if idle.is_zero() { client.pool_max_idle_per_host(0) } else { client.pool_idle_timeout(idle) };
            if is_plain {
                client = client.tls_certs_only([]);
            }
            if !proxy.is_nothing() {
                let [server, bypass, username, password] =
                    ["server", "bypass", "username", "password"].map(|name| proxy.field(name).as_text().cloned());
                let mut proxy = reqwest::Proxy::all(&*server.unwrap_or_default()).map_err(failed)?;
                if let Some(username) = username {
                    proxy = proxy.basic_auth(&username, &password.unwrap_or_default());
                }
                client = client.proxy(proxy.no_proxy(bypass.and_then(|bypass| NoProxy::from_string(&bypass))));
            }
            Ok(client)
        };
        let client = make()?.build();
        // A small container has no certificates. Like Node, EveryTest then takes those that Mozilla trusts.
        #[cfg(target_os = "linux")]
        let client = match client {
            Err(_) => {
                let roots = webpki_root_certs::TLS_SERVER_ROOT_CERTS.iter().filter_map(|root| Certificate::from_der(root).ok());
                make()?.tls_certs_only(roots).build()
            }
            made => made,
        };
        let client = client.map_err(failed)?;
        self.known.borrow_mut().insert(key, client.clone());
        Ok(client)
    }

    /// Takes in a header `keep-alive`, such as `timeout=5, max=100`.
    fn hear(&self, url: &Url, header: &str) {
        let seconds = header.split(',').find_map(|part| part.trim().strip_prefix("timeout=")?.parse().ok());
        if let Some(idle) = seconds.map(|seconds| Duration::from_secs(seconds).saturating_sub(SPARE))
            && idle < IDLE
        {
            self.idle.borrow_mut().insert(url.origin().ascii_serialization(), idle);
        }
    }
}

/// Whether the server closed the connection instead of answering.
fn is_cut(error: &reqwest::Error) -> bool {
    let causes = std::iter::successors(Some(error as &dyn std::error::Error), |error| error.source());
    causes.into_iter().any(|cause| {
        cause.downcast_ref::<std::io::Error>().is_some_and(|error| error.kind() == std::io::ErrorKind::ConnectionReset)
            || cause.downcast_ref::<hyper::Error>().is_some_and(hyper::Error::is_incomplete_message)
    })
}

/// Headers in the order they were given. A later one replaces its namesake, whatever its case.
#[derive(Clone, Default)]
struct Headers(Vec<(String, String)>);

impl Headers {
    fn set(&mut self, name: &str, value: String) {
        self.0.retain(|(known, _)| !known.eq_ignore_ascii_case(name));
        self.0.push((name.to_owned(), value));
    }

    fn add(&mut self, more: &Value) {
        if let Value::Object(more) = more {
            for (name, value) in more.fields.borrow().iter().filter(|(_, value)| !matches!(value, Value::Undefined)) {
                self.set(name, value.to_text());
            }
        }
    }

    fn get(&self, name: &str) -> Option<&str> {
        self.0.iter().find(|(known, _)| known.eq_ignore_ascii_case(name)).map(|(_, value)| value.as_str())
    }
}

struct Answer {
    url: Url,
    status: u16,
    reason: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

/// Undoes what `content-encoding` names.
fn decompress(encoding: Option<&str>, body: Vec<u8>) -> std::io::Result<Vec<u8>> {
    let mut out = Vec::new();
    match encoding.map(str::to_ascii_lowercase).as_deref() {
        _ if body.is_empty() => return Ok(body),
        Some("gzip" | "x-gzip") => flate2::read::MultiGzDecoder::new(&body[..]).read_to_end(&mut out)?,
        Some("br") => brotli::Decompressor::new(&body[..], 4096).read_to_end(&mut out)?,
        // Some servers leave out the zlib wrapper that the name asks for.
        Some("deflate") if body[0] & 0x0f == 8 => flate2::read::ZlibDecoder::new(&body[..]).read_to_end(&mut out)?,
        Some("deflate") => flate2::read::DeflateDecoder::new(&body[..]).read_to_end(&mut out)?,
        _ => return Ok(body),
    };
    Ok(out)
}

type Body = Option<(String, Vec<u8>)>;

/// The body of a request, and what type it is unless the headers say so.
async fn encode_body(world: &Rc<World>, options: &Value, headers: &Headers) -> Flow<Body> {
    let [data, form, multipart] = ["data", "form", "multipart"].map(|name| options.field(name));
    if [&data, &form, &multipart].iter().filter(|body| !matches!(body, Value::Undefined)).count() > 1 {
        return Err(Stop::error("only one of \"data\", \"form\" and \"multipart\" can be given"));
    }
    for (name, form) in [("form", &form), ("multipart", &multipart)] {
        if let Some(remote) = form.as_host::<Remote>() {
            let encoded = remote.form(world, name).await?;
            read(world, std::slice::from_ref(&encoded)).await?;
            let body = encoded.field("body").as_host::<Bytes>().map(|bytes| bytes.content().clone()).unwrap_or_default();
            return Ok(Some((encoded.field("type").to_text(), body)));
        }
    }
    for body in [&data, &form, &multipart] {
        only_local(body, "sending")?;
    }
    let binary = || "application/octet-stream".to_owned();
    if let Value::Object(form) = &form {
        let fields = form.fields.borrow();
        let pairs = fields.iter().filter(|(_, value)| !matches!(value, Value::Undefined));
        let pairs: Vec<_> = pairs.map(|(name, value)| (name.to_string(), value.to_text())).collect();
        return Ok(Some(("application/x-www-form-urlencoded".to_owned(), web::serialize(&pairs).into_bytes())));
    }
    if let Value::Object(parts) = &multipart {
        return Ok(Some(encode_parts(&parts.fields.borrow())));
    }
    if let Some(bytes) = data.as_host::<Bytes>() {
        return Ok(Some((binary(), bytes.content().clone())));
    }
    let json = |value: &Value| value.to_json().unwrap_or_default().to_string().into_bytes();
    Ok(match &data {
        Value::Undefined => None,
        Value::Text(text) => {
            let kind = headers.get("content-type").map_or_else(binary, ToOwned::to_owned);
            let is_json = serde_json::from_str::<serde::de::IgnoredAny>(text).is_ok();
            let body = if kind.contains("application/json") && !is_json { json(&data) } else { text.as_bytes().to_vec() };
            Some((kind, body))
        }
        data => Some(("application/json".to_owned(), json(data))),
    })
}

fn encode_parts(parts: &Fields) -> (String, Vec<u8>) {
    let boundary = format!("----everytest{:x}", seconds().to_bits());
    let quoted = |text: &str| text.replace('"', "%22").replace('\r', "%0D").replace('\n', "%0A");
    let mut body = Vec::new();
    for (name, value) in parts.iter().filter(|(_, value)| !matches!(value, Value::Undefined)) {
        body.extend(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{}\"", quoted(name)).bytes());
        if let Some(content) = value.field("buffer").as_host::<Bytes>() {
            let kind = value.field("mimeType");
            let kind = kind.as_text().map_or("application/octet-stream", |kind| kind);
            body.extend(
                format!("; filename=\"{}\"\r\nContent-Type: {kind}\r\n\r\n", quoted(&value.field("name").to_text())).bytes(),
            );
            body.extend(content.content().iter());
        } else {
            body.extend(format!("\r\n\r\n{}", value.to_text()).bytes());
        }
        body.extend(b"\r\n");
    }
    body.extend(format!("--{boundary}--\r\n").bytes());
    (format!("multipart/form-data; boundary={boundary}"), body)
}

// --- the API ---

/// Sends requests with the options and cookies it was made with.
pub struct Requests {
    options: Fields,
    jar: Jar,
    is_disposed: Cell<bool>,
}

/// Options that change what a server sees, which are not built yet.
const UNSUPPORTED: &[&str] = &["clientCertificates"];
/// The options of a test that its API requests follow.
pub const OPTIONS: &[&str] =
    &["baseURL", "extraHTTPHeaders", "httpCredentials", "ignoreHTTPSErrors", "proxy", "storageState", "userAgent"];

/// Every method of the things in this file, for telling whether a file can run before it does.
pub const METHODS: &[&str] = &[
    "body",
    "delete",
    "dispose",
    "fetch",
    "get",
    "head",
    "headers",
    "headersArray",
    "json",
    "newContext",
    "ok",
    "patch",
    "post",
    "put",
    "status",
    "statusText",
    "storageState",
    "text",
    "url",
];

/// What an earlier session had stored, from a file or as it is.
pub fn read_state(world: &World, state: &Value) -> Flow<Value> {
    let Value::Text(path) = state else { return Ok(state.clone()) };
    let path = world.directory.join(&**path);
    let text = fs::read_to_string(&path).map_err(|error| Stop::error(format!("cannot read {}: {error}", path.display())))?;
    let state = serde_json::from_str(&text).map_err(|error| Stop::error(format!("{}: {error}", path.display())))?;
    Ok(Value::from_json(&state))
}

pub fn save_state(world: &World, state: Value, path: &Value) -> Flow<Value> {
    if let Value::Text(path) = path {
        let path = world.directory.join(&**path);
        let saved = path.parent().map_or(Ok(()), fs::create_dir_all).and_then(|()| {
            fs::write(&path, serde_json::to_string_pretty(&state.to_json().unwrap_or_default()).unwrap_or_default())
        });
        saved.map_err(|error| Stop::error(format!("cannot write {}: {error}", path.display())))?;
    }
    Ok(state)
}

/// The cookies a test gives, as far as they are complete.
pub fn cookies_of(state: &Value) -> Flow<Vec<Cookie>> {
    let cookies = state.field("cookies").to_json().unwrap_or_else(|| json!([]));
    serde_json::from_value(cookies).map_err(|error| Stop::error(format!("the cookies of a stored session: {error}")))
}

impl Requests {
    pub fn open(world: &World, options: Fields) -> Flow<Value> {
        let cookies = match options.get("storageState").filter(|state| !state.is_nothing()) {
            Some(state) => cookies_of(&read_state(world, state)?)?,
            None => Vec::new(),
        };
        Self::with(options, Jar::Own(RefCell::new(cookies)))
    }

    pub fn with(options: Fields, jar: Jar) -> Flow<Value> {
        for name in UNSUPPORTED {
            if options.get(*name).is_some_and(|value| !value.is_nothing()) {
                return Err(Stop::gap(format_args!("the option \"{name}\" for API requests")));
            }
        }
        Ok(Value::Host(Rc::new(Self { options, jar, is_disposed: Cell::default() })))
    }

    fn option(&self, given: &Value, name: &str) -> Value {
        match given.field(name) {
            Value::Undefined => self.options.get(name).cloned().unwrap_or_default(),
            given => given,
        }
    }

    fn authorization(&self, url: &Url) -> Option<String> {
        let credentials = self.options.get("httpCredentials").filter(|credentials| !credentials.is_nothing())?;
        let origin = credentials.field("origin");
        if !origin.is_nothing() && Url::parse(&origin.to_text()).ok()?.origin() != url.origin() {
            return None;
        }
        let pair = format!("{}:{}", credentials.field("username").to_text(), credentials.field("password").to_text());
        Some(format!("Basic {}", web::to_base64(pair.as_bytes())))
    }

    async fn send(&self, world: &Rc<World>, address: &str, mut method: Method, options: &Value) -> Flow<Rc<Answer>> {
        if self.is_disposed.get() {
            return Err(Stop::error("the request context has been disposed"));
        }
        let base = self.options.get("baseURL").cloned().unwrap_or_default();
        let base = if base.is_nothing() { Value::Undefined } else { base };
        let mut url = web::Address::parse(&address.into(), &base)?;
        let params = Query::read(&options.field("params"))?;
        if !params.is_empty() {
            url.query_pairs_mut().extend_pairs(params);
        }
        let mut headers = Headers::default();
        let agent = match self.options.get("userAgent").and_then(Value::as_text) {
            Some(agent) => agent.to_string(),
            None => self.jar.user_agent(world).await?,
        };
        for (name, value) in [("user-agent", &*agent), ("accept", "*/*"), ("accept-encoding", "gzip,deflate,br")] {
            headers.set(name, value.to_owned());
        }
        headers.add(self.options.get("extraHTTPHeaders").unwrap_or(&Value::Undefined));
        headers.add(&options.field("headers"));
        let mut body = encode_body(world, options, &headers).await?;
        if let Some((kind, _)) = &body
            && headers.get("content-type").is_none()
        {
            headers.set("content-type", kind.clone());
        }
        let always = self
            .options
            .get("httpCredentials")
            .is_some_and(|given| given.field("send").as_text().is_some_and(|when| &**when == "always"));
        if always
            && headers.get("authorization").is_none()
            && let Some(authorization) = self.authorization(&url)
        {
            headers.set("authorization", authorization);
        }

        let allowed = super::builtins::index(&self.option(options, "maxRedirects")).unwrap_or(20);
        let retries = super::builtins::index(&self.option(options, "maxRetries")).unwrap_or(0);
        let is_trusting = self.option(options, "ignoreHTTPSErrors").is_true();
        let proxy = super::settings::proxy(&self.option(options, "proxy"));
        for redirects in 0.. {
            let client = &world.clients.get(&url, is_trusting, &proxy)?;
            let mut answer = self.ask(world, client, &url, &method, &headers, &body, None, retries).await?;
            if answer.status == 401
                && headers.get("authorization").is_none()
                && let Some(authorization) = self.authorization(&url)
            {
                answer = self.ask(world, client, &url, &method, &headers, &body, Some(authorization), retries).await?;
            }
            let location =
                answer.headers.iter().find(|(name, _)| name.eq_ignore_ascii_case("location")).map(|(_, to)| to.clone());
            let location = location.filter(|_| matches!(answer.status, 301 | 302 | 303 | 307 | 308) && allowed > 0);
            let Some(location) = location else {
                if self.option(options, "failOnStatusCode").is_true() && !answer.is_ok() {
                    return Err(Stop::error(answer.explain()));
                }
                return Ok(Rc::new(answer));
            };
            if redirects >= allowed {
                break;
            }
            let next = url.join(&location).map_err(|_| Stop::error(format!("a redirect to an invalid address: {location}")))?;
            let mut dropped =
                if next.origin() == url.origin() { vec!["cookie"] } else { vec!["cookie", "authorization", "host"] };
            let is_reading = matches!(method, Method::GET | Method::HEAD);
            if (answer.status == 303 && !is_reading) || (answer.status < 303 && method == Method::POST) {
                method = Method::GET;
                body = None;
                dropped.extend(["content-type", "content-length", "content-encoding"]);
            }
            headers.0.retain(|(name, _)| !dropped.iter().any(|dropped| name.eq_ignore_ascii_case(dropped)));
            url = next;
        }
        Err(Stop::error(format!("more than {allowed} redirects")))
    }

    /// One request and its whole answer.
    #[expect(clippy::too_many_arguments, reason = "they are the request")]
    async fn ask(
        &self,
        world: &World,
        client: &Client,
        url: &Url,
        method: &Method,
        headers: &Headers,
        body: &Body,
        authorization: Option<String>,
        retries: usize,
    ) -> Flow<Answer> {
        let failed = |error: reqwest::Error| {
            // The cause says more than "error sending request".
            let mut cause: &dyn std::error::Error = &error;
            while let Some(deeper) = cause.source() {
                cause = deeper;
            }
            cause.to_string()
        };
        let mut request = client.request(method.clone(), url.clone());
        for (name, value) in headers.0.iter().filter(|(name, _)| !name.eq_ignore_ascii_case("content-length")) {
            request = request.header(name, value);
        }
        if let Some(authorization) = authorization {
            request = request.header("authorization", authorization);
        }
        if headers.get("cookie").is_none() {
            let cookies = self.jar.read(world).await?;
            let sent: Vec<_> = cookies
                .iter()
                .filter(|cookie| cookie.is_sent_to(url))
                .map(|cookie| format!("{}={}", cookie.name, cookie.value))
                .collect();
            if !sent.is_empty() {
                request = request.header("cookie", sent.join("; "));
            }
        }
        if let Some((_, body)) = body {
            request = request.body(body.clone());
        } else if !matches!(*method, Method::GET | Method::HEAD) {
            request = request.header("content-length", "0");
        }
        let request = request.build().map_err(|error| Stop::error(failed(error)))?;
        let mut tried = 0;
        let (response, raw) = loop {
            let sent = async {
                let mut response = client.execute(request.try_clone().expect("its body is no stream")).await?;
                let mut raw = Vec::new();
                while let Some(part) = response.chunk().await? {
                    raw.extend(part);
                }
                reqwest::Result::Ok((response, raw))
            };
            match sent.await {
                Ok(answered) => break answered,
                Err(error) if tried < retries && is_cut(&error) => sleep(BACKOFF * 2_u32.saturating_pow(tried as u32)).await,
                Err(error) if retries > 0 && tried == retries => {
                    return Err(Stop::error(format!("Failed after {} attempt(s): {}", tried + 1, failed(error))));
                }
                Err(error) => return Err(Stop::error(failed(error))),
            }
            tried += 1;
        };
        let status = response.status();
        let reason = response
            .extensions()
            .get::<hyper::ext::ReasonPhrase>()
            .map(|reason| String::from_utf8_lossy(reason.as_bytes()).into_owned());
        let received = response.headers().iter();
        let received: Vec<_> =
            received.map(|(name, value)| (name.to_string(), String::from_utf8_lossy(value.as_bytes()).into_owned())).collect();
        let encoding = received.iter().find(|(name, _)| name == "content-encoding").map(|(_, encoding)| encoding.clone());
        if let Some((_, header)) = received.iter().find(|(name, _)| name == "keep-alive") {
            world.clients.hear(url, header);
        }
        for (_, header) in received.iter().filter(|(name, _)| name == "set-cookie") {
            if let Some(cookie) = Cookie::parse(header, url) {
                self.jar.write(world, cookie).await;
            }
        }
        Ok(Answer {
            url: url.clone(),
            status: status.as_u16(),
            reason: reason.unwrap_or_else(|| status.canonical_reason().unwrap_or_default().to_owned()),
            headers: received,
            body: decompress(encoding.as_deref(), raw)
                .map_err(|error| Stop::error(format!("cannot decompress the answer: {error}")))?,
        })
    }
}

impl Host for Requests {
    fn kind(&self) -> &'static str {
        "request"
    }

    fn call(self: Rc<Self>, world: Rc<World>, method: Name, arguments: Vec<Value>) -> Local<Flow<Value>> {
        Box::pin(async move {
            let argument = |at: usize| arguments.get(at).cloned().unwrap_or_default();
            let (first, options) = (argument(0), argument(1));
            let verb = match &*method {
                "get" | "post" | "put" | "patch" | "delete" | "head" => method.to_uppercase(),
                "fetch" => options.field("method").as_text().map_or_else(|| "GET".to_owned(), |verb| verb.to_uppercase()),
                "dispose" => {
                    self.is_disposed.set(true);
                    return Ok(Value::Undefined);
                }
                "storageState" => {
                    if let Jar::Browser(context) = &self.jar {
                        return Rc::clone(context).call(world, method, arguments).await;
                    }
                    let cookies = serde_json::to_value(self.jar.read(&world).await?).unwrap_or_default();
                    return save_state(
                        &world,
                        Value::from_json(&json!({ "cookies": cookies, "origins": [] })),
                        &first.field("path"),
                    );
                }
                _ => return Err(Stop::gap(format_args!("request.{method}()"))),
            };
            let address = match &first {
                Value::Text(address) => address.to_string(),
                other if other.as_host::<web::Address>().is_some() => other.to_text(),
                _ => return Err(Stop::gap(format_args!("request.{method}() with a Request"))),
            };
            let verb = Method::from_bytes(verb.as_bytes()).map_err(|_| Stop::error(format!("{verb} is not a method")))?;
            let title = format!("request.{method}('{address}')");
            let limit = Some(self.option(&options, "timeout").as_number().unwrap_or(30_000.0));
            let send = async {
                let limit = world.time_left(limit);
                let send = timeout(Duration::from_millis(limit), self.send(&world, &address, verb.clone(), &options));
                match spend(&world, phase::REQUEST, None, send).await {
                    Ok(Err(stop)) => Err(stop.reword(|message| format!("{title}: {message}"))),
                    Ok(answer) => answer,
                    Err(_) => Err(Stop::named("TimeoutError", format!("{title}: no complete answer within {limit}ms"))),
                }
            };
            let key = || format!("{verb} {address} {}", options.show());
            let done =
                async { perform(&world, key, false, None, send).await.unwrap_or_else(|_| Err(Stop::error("the test changed"))) };
            let answer = record(&world, || title.clone(), "call", done).await?;
            Ok(Value::Host(Rc::new(ApiResponse { answer, is_disposed: Cell::default() })))
        })
    }
}

impl Answer {
    fn is_ok(&self) -> bool {
        (200..300).contains(&self.status)
    }

    /// What the server answered, for people and agents reading a failure.
    fn explain(&self) -> String {
        let body = String::from_utf8_lossy(&self.body);
        let body: String = body.chars().take(1000).collect();
        let body = if body.is_empty() { body } else { format!("\n\n{body}") };
        format!("{} {} from {}{body}", self.status, self.reason, self.url)
    }
}

pub struct ApiResponse {
    answer: Rc<Answer>,
    is_disposed: Cell<bool>,
}

/// Headers by lowercase name; those that came more than once are joined.
pub fn merged_headers(headers: &[(String, String)]) -> Vec<(String, String)> {
    let mut merged: Vec<(String, String)> = Vec::new();
    for (name, value) in headers {
        let name = name.to_ascii_lowercase();
        match merged.iter_mut().find(|(known, _)| *known == name) {
            Some((_, known)) => {
                known.push_str(if name == "set-cookie" { "\n" } else { ", " });
                known.push_str(value);
            }
            None => merged.push((name, value.clone())),
        }
    }
    merged
}

impl ApiResponse {
    /// `toBeOK`: why it does not hold, if so.
    pub fn check(&self, not: bool) -> Flow<()> {
        if self.answer.is_ok() != not {
            return Ok(());
        }
        let title = if not { "expect(response).not.toBeOK()" } else { "expect(response).toBeOK()" };
        Err(Stop::error(format!("{title} failed\n\nReceived: {}", self.answer.explain())))
    }
}

/// The JSON in a body.
/// The names and values of a `cookie` header.
pub fn cookie_pairs(header: &str) -> impl Iterator<Item = (&str, &str)> {
    header.split(';').filter_map(|pair| pair.trim().split_once('='))
}

impl Host for ApiResponse {
    fn kind(&self) -> &'static str {
        "response"
    }

    fn call(self: Rc<Self>, _: Rc<World>, method: Name, _: Vec<Value>) -> Local<Flow<Value>> {
        let answer = &self.answer;
        let outcome = match &*method {
            "body" | "text" | "json" if self.is_disposed.get() => Err(Stop::error("the response has been disposed")),
            "body" => Ok(Bytes::value(answer.body.clone())),
            "text" => Ok(String::from_utf8_lossy(&answer.body).into_owned().into()),
            "json" => Value::parse(&answer.body),
            "ok" => Ok(answer.is_ok().into()),
            "status" => Ok(f64::from(answer.status).into()),
            "statusText" => Ok(answer.reason.as_str().into()),
            "url" => Ok(answer.url.as_str().into()),
            "headers" => Ok(web::fields(merged_headers(&answer.headers))),
            "headersArray" => Ok(Value::list(
                answer
                    .headers
                    .iter()
                    .map(|(name, value)| web::fields([("name".to_owned(), name.clone()), ("value".to_owned(), value.clone())])),
            )),
            "dispose" => {
                self.is_disposed.set(true);
                Ok(Value::Undefined)
            }
            _ => Err(Stop::gap(format_args!("response.{method}()"))),
        };
        Box::pin(std::future::ready(outcome))
    }
}

/// `playwright.request`, whose contexts start from the options of the running test.
pub struct RequestFactory;

impl Host for RequestFactory {
    fn kind(&self) -> &'static str {
        "playwright.request"
    }

    fn call(self: Rc<Self>, world: Rc<World>, method: Name, arguments: Vec<Value>) -> Local<Flow<Value>> {
        let outcome = if &*method == "newContext" {
            let mut options: Fields = OPTIONS.iter().map(|name| (Name::from(*name), world.option(name))).collect();
            if let Some(Value::Object(given)) = arguments.first() {
                options.extend(given.fields.borrow().clone());
            }
            Requests::open(&world, options)
        } else {
            Err(Stop::gap(format_args!("playwright.request.{method}()")))
        };
        Box::pin(std::future::ready(outcome))
    }
}

/// The content of a file a test names.
pub fn read_file(world: &World, path: &str) -> Flow<Vec<u8>> {
    let path = world.directory.join(path);
    fs::read(&path).map_err(|error| Stop::error(format!("cannot read {}: {error}", path.display())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stores_cookies_like_a_browser() {
        let url = Url::parse("http://shop.test/a/b?c").unwrap();
        let cookie = Cookie::parse("token = x=y ; Path=/ ; HttpOnly; SameSite=strict", &url).unwrap();
        assert_eq!((&*cookie.name, &*cookie.value, &*cookie.path), ("token", "x=y", "/"));
        assert!(cookie.http_only && cookie.same_site == "Strict");
        assert_eq!(Cookie::parse("a=1", &url).unwrap().path, "/a");
        assert_eq!(Cookie::parse("a=1; Domain=shop.test", &url).unwrap().domain, ".shop.test");
        assert!(Cookie::parse("a=1; Domain=other.test", &url).is_none());
        assert!(Cookie::parse("nothing", &url).is_none());
    }

    #[test]
    fn sends_cookies_only_where_they_belong() {
        let cookie = |text: &str| Cookie::parse(text, &Url::parse("http://shop.test/a/").unwrap()).unwrap();
        let is_sent = |cookie: &Cookie, url: &str| cookie.is_sent_to(&Url::parse(url).unwrap());
        assert!(is_sent(&cookie("a=1"), "http://shop.test/a/deep"));
        assert!(!is_sent(&cookie("a=1"), "http://shop.test/abc"));
        assert!(!is_sent(&cookie("a=1; Secure"), "http://shop.test/a"));
        assert!(is_sent(&cookie("a=1; Domain=shop.test; Path=/"), "https://www.shop.test/"));
    }
}
