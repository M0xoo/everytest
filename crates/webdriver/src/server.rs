//! Takes the commands over HTTP and gives them to their sessions.

use std::{
    collections::HashMap,
    convert::Infallible,
    env, io,
    net::{IpAddr, SocketAddr},
    sync::{
        Arc, Mutex as Sync, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use everytest_protocol::{Method as Ask, PluginError, to_json};
use http_body_util::{BodyExt, Full, Limited};
use hyper::{
    Request, Response, StatusCode,
    body::{Bytes, Incoming},
    header,
    server::conn::http1,
    service::service_fn,
};
use hyper_util::rt::TokioIo;
use serde_json::{Map, Value, json};
use tokio::{net::TcpListener, sync::Mutex, time::sleep};

use crate::{
    android, companion,
    failure::{Failure, Kind, Result},
    ios,
    plugin::Plugin,
    session::{Platform, Session},
};

pub struct Options {
    pub address: IpAddr,
    pub port: u16,
    /// How many emulators there may be, for as many sessions at once.
    pub devices: usize,
}

/// A file can be a part of a command.
const LARGEST_BODY: usize = 1 << 30;
const COMMAND_WITHIN: u64 = 60;

struct Running {
    session: Mutex<Session>,
    /// When the last command ended.
    used: Sync<Instant>,
    /// How long the client may be silent; nothing for as long as it wants.
    patience: Option<Duration>,
    title: String,
}

pub struct Server {
    options: Options,
    listener: TcpListener,
    sessions: Sync<HashMap<String, Arc<Running>>>,
    plugins: Mutex<HashMap<&'static str, Arc<Plugin>>>,
    count: AtomicU64,
}

fn lock<T>(what: &Sync<T>) -> std::sync::MutexGuard<'_, T> {
    what.lock().unwrap_or_else(PoisonError::into_inner)
}

fn invalid_session(id: &str) -> Failure {
    Failure::new(Kind::InvalidSession, format!("there is no session `{id}`, or it has ended"))
}

/// Whether a request comes from a program. A web page could reach this server as well, and says where it is from.
fn is_from_a_program(headers: &hyper::HeaderMap, address: IpAddr) -> bool {
    let host = headers.get(header::HOST).and_then(|host| host.to_str().ok()).unwrap_or_default();
    let host = host.rsplit_once(':').filter(|(_, port)| port.parse::<u16>().is_ok()).map_or(host, |(host, _)| host);
    let host = host.trim_matches(['[', ']']);
    let is_known =
        host.is_empty() || host.eq_ignore_ascii_case("localhost") || host.parse::<IpAddr>().is_ok() || !address.is_loopback();
    is_known && !headers.contains_key(header::ORIGIN)
}

/// The capabilities a client wants, without the prefix that Appium gives them.
fn wanted(body: &Value) -> Result<Map<String, Value>> {
    let all = &body["capabilities"];
    let parts = [&all["alwaysMatch"], &all["firstMatch"][0]];
    let mut wanted = Map::new();
    for (name, value) in parts.into_iter().filter_map(Value::as_object).flatten() {
        match name.split_once(':') {
            Some(("appium", "options")) => wanted.extend(value.as_object().cloned().unwrap_or_default()),
            Some(("appium", name)) => drop(wanted.insert(name.to_owned(), value.clone())),
            // Clouds and reporters have their own, and one of them may say what the test is called.
            Some(_) => {
                let title = ["name", "sessionName"].iter().find_map(|name| value[*name].as_str());
                if let Some(title) = title {
                    wanted.entry("name").or_insert_with(|| title.into());
                }
            }
            // What every WebDriver client sends along.
            None if matches!(&**name, "webSocketUrl" | "unhandledPromptBehavior" | "wdio-ics:options") => {}
            None => drop(wanted.insert(name.clone(), value.clone())),
        }
    }
    wanted.retain(|_, value| !value.is_null());
    if wanted.is_empty() {
        return Err(Failure::new(Kind::SessionNotCreated, "there are no W3C capabilities"));
    }
    Ok(wanted)
}

impl Server {
    pub async fn bind(options: Options) -> io::Result<Arc<Self>> {
        let listener = TcpListener::bind(SocketAddr::new(options.address, options.port)).await?;
        let (sessions, plugins, count) = Default::default();
        Ok(Arc::new(Self { options, listener, sessions, plugins, count }))
    }

    pub fn address(&self) -> io::Result<SocketAddr> {
        self.listener.local_addr()
    }

    /// Answers clients for as long as it is polled.
    pub async fn serve(self: &Arc<Self>) -> io::Result<()> {
        let watching = Arc::clone(self);
        tokio::spawn(async move { watching.end_abandoned().await });
        loop {
            let (stream, _) = self.listener.accept().await?;
            let _ = stream.set_nodelay(true);
            let server = Arc::clone(self);
            tokio::spawn(async move {
                let answer = service_fn(|request| {
                    let server = Arc::clone(&server);
                    async move { Ok::<_, Infallible>(server.answer(request).await) }
                });
                // A client that goes away in the middle is nobody's fault here.
                let _ = http1::Builder::new().serve_connection(TokioIo::new(stream), answer).await;
            });
        }
    }

    /// Ends all sessions and leaves the devices as they were.
    pub async fn stop(&self) {
        let running: Vec<_> = lock(&self.sessions).drain().map(|(_, running)| running).collect();
        for running in running {
            let _ = running.session.lock().await.end().await;
        }
        for (_, plugin) in self.plugins.lock().await.drain() {
            plugin.stop().await;
        }
    }

    async fn end_abandoned(self: Arc<Self>) {
        loop {
            sleep(Duration::from_secs(1)).await;
            let is_abandoned = |running: &Running| {
                running.session.try_lock().is_ok()
                    && running.patience.is_some_and(|patience| lock(&running.used).elapsed() > patience)
            };
            let ended: Vec<_> = lock(&self.sessions).extract_if(|_, running| is_abandoned(running)).collect();
            for (_, running) in ended {
                println!("  - {}: no command for too long", running.title);
                let _ = running.session.lock().await.end().await;
            }
        }
    }

    async fn answer(self: Arc<Self>, request: Request<Incoming>) -> Response<Full<Bytes>> {
        let (head, body) = request.into_parts();
        let answer = if is_from_a_program(&head.headers, self.options.address) {
            // A client that gives up must not leave a command half done.
            let work = tokio::spawn(async move {
                let body = Limited::new(body, LARGEST_BODY).collect().await;
                let body = body.map_err(|error| Failure::argument(format!("the command did not arrive: {error}")))?.to_bytes();
                let body = if body.is_empty() { Ok(Value::Null) } else { serde_json::from_slice(&body) };
                let body = body.map_err(|error| Failure::argument(format!("the command is no JSON: {error}")))?;
                self.route(head.method.as_str(), head.uri.path(), &body).await
            });
            work.await.unwrap_or_else(|error| Err(Failure::unknown(format!("the command failed: {error}"))))
        } else {
            Err(Failure::unknown("web pages may not use this server"))
        };
        let (status, value) = match answer {
            Ok(value) => (200, value),
            Err(Failure { kind, message }) => {
                let (error, status) = kind.told();
                (status, json!({ "error": error, "message": message, "stacktrace": "" }))
            }
        };
        let mut response = Response::new(Full::new(json!({ "value": value }).to_string().into()));
        *response.status_mut() = StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        let headers = response.headers_mut();
        headers.insert(header::CONTENT_TYPE, header::HeaderValue::from_static("application/json; charset=utf-8"));
        headers.insert(header::CACHE_CONTROL, header::HeaderValue::from_static("no-cache"));
        response
    }

    async fn route(&self, method: &str, path: &str, body: &Value) -> Result<Value> {
        let path = path.strip_prefix("/wd/hub").unwrap_or(path);
        let parts: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();
        match (method, &*parts) {
            ("GET", ["status"]) => {
                Ok(json!({ "ready": true, "message": "EveryTest is ready", "build": { "version": env!("CARGO_PKG_VERSION") } }))
            }
            ("POST", ["session"]) => self.open(body).await,
            ("GET", ["sessions"] | ["appium", "sessions"]) => {
                Ok(lock(&self.sessions).iter().map(|(id, running)| json!({ "id": id, "title": running.title })).collect())
            }
            ("DELETE", ["session", id]) => {
                let running = lock(&self.sessions).remove(*id).ok_or_else(|| invalid_session(id))?;
                running.session.lock().await.end().await?;
                println!("  - {}", running.title);
                Ok(Value::Null)
            }
            (_, ["session", id, command @ ..]) => {
                let running = lock(&self.sessions).get(*id).cloned().ok_or_else(|| invalid_session(id))?;
                let mut session = running.session.lock().await;
                let answer = session.answer(method, command, body).await;
                *lock(&running.used) = Instant::now();
                answer
            }
            _ => Err(Failure::new(Kind::UnknownCommand, format!("`{method} {path}` is not supported by EveryTest"))),
        }
    }

    async fn plugin(&self, name: &'static str) -> std::result::Result<Arc<Plugin>, PluginError> {
        let mut plugins = self.plugins.lock().await;
        if let Some(running) = plugins.get(name).filter(|plugin| !plugin.is_gone()) {
            return Ok(Arc::clone(running));
        }
        let started = Arc::new(Plugin::start(name).await?);
        plugins.insert(name, Arc::clone(&started));
        Ok(started)
    }

    async fn open(&self, body: &Value) -> Result<Value> {
        let not_created = |failure: Failure| Failure { kind: Kind::SessionNotCreated, ..failure };
        let mut wanted = wanted(body)?;
        let platform = wanted.get("platformName").and_then(Value::as_str).unwrap_or_default().to_owned();
        let platform = match &*platform.to_lowercase() {
            "android" => Platform::Android,
            "ios" => Platform::Ios,
            _ => {
                let why = format!("the platformName `{platform}` is not supported yet; Android and iOS are");
                return Err(Failure::new(Kind::SessionNotCreated, why));
            }
        };
        let count = self.count.fetch_add(1, Ordering::Relaxed) + 1;
        let title = wanted.remove("name").and_then(|name| name.as_str().map(ToOwned::to_owned));
        let title = title.unwrap_or_else(|| format!("session {count}"));
        let (name, options) = match platform {
            Platform::Android => ("android", android::options(&wanted, self.options.devices)?),
            Platform::Ios => ("ios", ios::options(&wanted, self.options.devices)?),
        };
        if platform == Platform::Android {
            companion::place_image(&wanted)?;
        }
        let plugin = self.plugin(name).await.map_err(|error| not_created(error.into()))?;
        let setup = json!({ "directory": env::current_dir().unwrap_or_default(), "options": options });
        let setup = to_json(&setup).map_err(Failure::from)?;
        let phone = plugin.request(Ask::Open, None, None, Some(setup)).await.map_err(|error| not_created(error.into()))?;
        let phone = phone.as_u64().ok_or_else(|| Failure::new(Kind::SessionNotCreated, "the plugin did not open a session"))?;
        let mut session = Session::new(platform, plugin, phone, self.options.address.is_loopback());
        let begun = match platform {
            Platform::Android => session.begin(&wanted).await,
            Platform::Ios => session.begin_on_iphone(&wanted).await,
        };
        if let Err(failure) = begun {
            let _ = session.close().await;
            return Err(not_created(failure));
        }
        // It has to be hard to guess for others who can reach this server.
        let random = std::hash::BuildHasher::hash_one(&std::collections::hash_map::RandomState::new(), count);
        let more = std::hash::BuildHasher::hash_one(&std::collections::hash_map::RandomState::new(), &title);
        let id = format!(
            "{:08x}-{:04x}-4{:03x}-8{:03x}-{:012x}",
            random >> 32,
            random >> 16 & 0xffff,
            random & 0xfff,
            more >> 52,
            more & 0xffff_ffff_ffff
        );
        let capabilities = session.capabilities.clone();
        let patience = wanted.get("newCommandTimeout").and_then(Value::as_u64).unwrap_or(COMMAND_WITHIN);
        println!("  + {title}");
        let running = Running {
            session: Mutex::new(session),
            used: Sync::new(Instant::now()),
            patience: (patience > 0).then(|| Duration::from_secs(patience)),
            title,
        };
        lock(&self.sessions).insert(id.clone(), Arc::new(running));
        Ok(json!({ "sessionId": id, "capabilities": capabilities }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_capabilities_as_clients_send_them() {
        let told = wanted(&json!({ "capabilities": {
            "alwaysMatch": { "platformName": "Android", "appium:options": { "udid": "a" }, "bstack:options": { "sessionName": "Buys milk" } },
            "firstMatch": [{ "appium:noReset": true }],
        } }));
        assert_eq!(
            Value::from(told.unwrap()),
            json!({ "platformName": "Android", "udid": "a", "name": "Buys milk", "noReset": true })
        );
        assert!(wanted(&json!({ "desiredCapabilities": { "platformName": "Android" } })).is_err());
    }

    #[test]
    fn answers_programs_and_not_web_pages() {
        let here = IpAddr::from([127, 0, 0, 1]);
        let headers = |all: &[(header::HeaderName, &'static str)]| {
            all.iter().map(|(name, value)| (name.clone(), header::HeaderValue::from_static(value))).collect()
        };
        assert!(is_from_a_program(&headers(&[(header::HOST, "127.0.0.1:4723")]), here));
        assert!(is_from_a_program(&headers(&[(header::HOST, "localhost:4723")]), here));
        assert!(is_from_a_program(&headers(&[(header::HOST, "[::1]:4723")]), here));
        assert!(!is_from_a_program(&headers(&[(header::HOST, "evil.example:4723")]), here));
        assert!(!is_from_a_program(
            &headers(&[(header::HOST, "localhost:4723"), (header::ORIGIN, "https://evil.example")]),
            here
        ));
    }
}
