//! Answers the requests.

use std::{
    collections::BTreeMap,
    convert::Infallible,
    io::ErrorKind,
    path::Path,
    str::FromStr,
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, Instant},
};

use everytest_engine::{Error, Result};
use everytest_protocol::{PluginError, ci, connection::Start, sign_in};
use futures_util::{Stream, StreamExt};
use http_body_util::{BodyExt, Full, LengthLimitError, Limited, StreamBody, combinators::UnsyncBoxBody};
use hyper::{
    Method, Request, Response, StatusCode,
    body::{Bytes, Frame, Incoming},
    header::{
        AUTHORIZATION, CACHE_CONTROL, CONTENT_SECURITY_POLICY, CONTENT_TYPE, COOKIE, HeaderValue, LOCATION, ORIGIN,
        REFERRER_POLICY, SET_COOKIE, USER_AGENT, X_CONTENT_TYPE_OPTIONS,
    },
    server::conn::http1,
    service::service_fn,
};
use hyper_util::rt::{TokioIo, TokioTimer};
use serde::{Serialize, de::DeserializeOwned};
use tokio::net::TcpListener;
use url::form_urlencoded;

use crate::{
    accounts::{Accounts, Going, LEFT, SESSION},
    api::{
        self, ABOUT, About, CLOCK, HERE, JOBS, KeyFor, Leaving, Linked, Minutes, NewRole, OPENAPI, OWNER, Refusal, SIGN_IN,
        SIGNED_IN, TOKENS, Way,
    },
    backup,
    config::{self, Clock},
    jobs::JOB,
    machines::Machines,
    news::News,
    owner,
    projects::KEY,
    runs::{Reader, TELLER},
    store::{Opened, Store},
    tested::Wanted,
    versions::{self, OLDEST, OWN, VERSION},
    web,
};

/// How large a request may be that has no events and no picture.
const LARGEST: usize = 64 * 1024;
/// How long somebody may take to say what they want.
const PATIENCE: Duration = Duration::from_secs(20);
const PATIENCE_FOR_PART: Duration = Duration::from_secs(60);

/// Why a request gets no for an answer.
pub struct Refused {
    pub status: StatusCode,
    pub message: String,
}

impl Refused {
    pub fn invalid(message: impl Into<String>) -> Self {
        Self { status: StatusCode::BAD_REQUEST, message: message.into() }
    }

    pub fn unauthorized(message: impl Into<String>) -> Self {
        Self { status: StatusCode::UNAUTHORIZED, message: message.into() }
    }

    pub fn forbidden(message: impl Into<String>) -> Self {
        Self { status: StatusCode::FORBIDDEN, message: message.into() }
    }

    pub fn conflict(message: impl Into<String>) -> Self {
        Self { status: StatusCode::CONFLICT, message: message.into() }
    }

    pub fn not_found(message: impl Into<String>) -> Self {
        Self { status: StatusCode::NOT_FOUND, message: message.into() }
    }

    /// It may be there again when it is asked for later.
    pub fn unavailable(message: impl Into<String>) -> Self {
        Self { status: StatusCode::SERVICE_UNAVAILABLE, message: message.into() }
    }

    /// Only who runs the server gets to know more.
    fn broken(problem: &impl std::fmt::Display) -> Self {
        log(problem.to_string());
        Self { status: StatusCode::INTERNAL_SERVER_ERROR, message: "the server has a problem, and its log says which".into() }
    }
}

impl From<PluginError> for Refused {
    fn from(error: PluginError) -> Self {
        Self::broken(&error)
    }
}

impl From<Error> for Refused {
    fn from(error: Error) -> Self {
        Self::broken(&error)
    }
}

/// Says what went wrong, and the same thing again only after a minute: each request of a run can meet it.
pub fn log(problem: String) {
    static LAST: Mutex<Option<(String, Instant)>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap_or_else(PoisonError::into_inner);
    if last.as_ref().is_some_and(|(said, since)| *said == problem && since.elapsed() < Duration::from_secs(60)) {
        return;
    }
    eprintln!("  ! {problem}");
    *last = Some((problem, Instant::now()));
}

pub type Answer = Response<UnsyncBoxBody<Bytes, Infallible>>;

/// Runs the server that `file` describes, until it is interrupted.
pub async fn serve(file: &Path) -> Result<()> {
    let config = config::read(file)?;
    let listening = |source: std::io::Error| match source.kind() {
        ErrorKind::AddrInUse => Error::Setup(format!(
            "another program uses {} already. End it, or name another port as `listen` in {}",
            config.listen,
            file.display()
        )),
        _ => Error::Io { context: format!("cannot listen on {}", config.listen), source },
    };
    let listener = TcpListener::bind(config.listen).await.map_err(listening)?;
    let here = listener.local_addr().map_err(listening)?;
    let address = config.reached_at(here)?;
    let store = Store::open(config.storage, config.files, &config.directory).await?;
    backup::ready(&store, &config.directory, file).await?;
    let mut ways = BTreeMap::new();
    for (name, chosen) in config.sign_in {
        let way = Way { id: name.clone(), name: chosen.title.clone().unwrap_or_else(|| name.clone()) };
        ways.insert(name, (way, Opened::open(chosen, sign_in::KIND, &config.directory).await?));
    }
    let mut ci = BTreeMap::new();
    for (name, chosen) in config.ci {
        ci.insert(name, Opened::open(chosen, ci::KIND, &config.directory).await?);
    }
    let mut connections = BTreeMap::new();
    for (name, (of, chosen)) in config.connections {
        connections.insert(name, (of, Opened::open(chosen, everytest_protocol::news::KIND, &config.directory).await?));
    }
    let mut chats = BTreeMap::new();
    for (name, chosen) in config.chats {
        chats.insert(name, Opened::open(chosen, everytest_protocol::chat::KIND, &config.directory).await?);
    }
    let mut alerts = BTreeMap::new();
    for (name, (watched, chosen)) in config.alerts {
        alerts.insert(name, (watched, Opened::open(chosen, everytest_protocol::alert::KIND, &config.directory).await?));
    }
    let machines = match config.machines {
        Some(chosen) => {
            let machines = Machines::open(chosen, &config.directory, &store).await?;
            machines.offer.problems.iter().for_each(|problem| eprintln!("  ! machines: {problem}"));
            Some(machines)
        }
        None => None,
    };
    let news = News::new(config.private_webhooks)?;
    let (on, keep_runs, limits) = (config.on, config.keep_runs, config.limits);
    let accounts = Arc::new(Accounts {
        store,
        ways,
        ci,
        connections,
        chats,
        alerts,
        address,
        on,
        keep_runs,
        limits,
        machines,
        news,
        clock: config.clock,
    });
    if config.clock == Clock::Own {
        let clearing = Arc::clone(&accounts);
        tokio::spawn(async move {
            if let Err(error) = clearing.clear_rest().await {
                eprintln!("  ! what is left of removed runs is still there: {error}");
            }
        });
        tokio::spawn(Arc::clone(&accounts).tend());
        tokio::spawn(Arc::clone(&accounts).tell_on());
    }
    if accounts.ways.is_empty() {
        println!("  only the owner can sign in so far, by the link of `everytest server link`");
    }
    println!("  listening on http://{here}");
    tokio::select! {
        () = accept(listener, accounts) => Ok(()),
        () = stopped() => Ok(()),
    }
}

async fn stopped() {
    #[cfg(unix)]
    if let Ok(mut terminated) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
        tokio::select! {
            _ = terminated.recv() => {}
            _ = tokio::signal::ctrl_c() => {}
        }
        return;
    }
    let _ = tokio::signal::ctrl_c().await;
}

async fn accept(listener: TcpListener, accounts: Arc<Accounts>) {
    loop {
        let stream = match listener.accept().await {
            Ok((stream, _)) => stream,
            Err(error) => {
                // Such as too many open files, which passes.
                eprintln!("  ! cannot take a connection: {error}");
                tokio::time::sleep(Duration::from_millis(100)).await;
                continue;
            }
        };
        // Otherwise the end of an answer waits for 40 ms, until the other side has confirmed its beginning.
        let _ = stream.set_nodelay(true);
        let accounts = Arc::clone(&accounts);
        tokio::spawn(async move {
            let service = service_fn(|request| {
                let accounts = Arc::clone(&accounts);
                async move { Ok::<_, Infallible>(answer(&accounts, request).await) }
            });
            let mut http = http1::Builder::new();
            // Fails when the other side goes away, which is theirs to do.
            let _ =
                http.timer(TokioTimer::new()).header_read_timeout(PATIENCE).serve_connection(TokioIo::new(stream), service).await;
        });
    }
}

fn refusal(refused: Refused) -> Answer {
    json(refused.status, &Refusal { error: refused.message })
}

async fn answer(accounts: &Arc<Accounts>, request: Request<Incoming>) -> Answer {
    let answered = route(accounts, request).await;
    accounts.tell_now().await;
    let mut answer = answered.unwrap_or_else(refusal);
    // Addresses and answers have secrets in them.
    answer.headers_mut().insert(VERSION, HeaderValue::from_static(OWN));
    answer.headers_mut().entry(CACHE_CONTROL).or_insert("no-store".parse().expect("is a header"));
    answer.headers_mut().insert(REFERRER_POLICY, "no-referrer".parse().expect("is a header"));
    answer
}

async fn route(accounts: &Arc<Accounts>, request: Request<Incoming>) -> std::result::Result<Answer, Refused> {
    let path = request.uri().path().to_owned();
    if request.method() == Method::GET {
        if let Some(way) = path.strip_prefix(SIGN_IN) {
            let query = query(&request);
            let is_for_command = query.contains_key("port") || query.contains_key("challenge");
            return sent_to(&if is_for_command {
                accounts.leave_for_command(way, leaving(query)?).await?
            } else {
                accounts.leave_for_page(way, query.get("page").map_or("/", String::as_str)).await?
            });
        }
        if let Some(way) = path.strip_prefix(SIGNED_IN) {
            return sent_to(&accounts.come_back(way, query(&request), cookie(&request, &accounts.cookie_name(LEFT))).await?);
        }
        if path != ABOUT
            && !path.starts_with("/v1/")
            && let Some(page) = web::answer(&path)
        {
            return Ok(page);
        }
    }
    if path != ABOUT {
        versions::check(request.headers().get(USER_AGENT).and_then(|agent| agent.to_str().ok()))?;
    }
    if let Some(secret) = path.strip_prefix(OWNER).and_then(|rest| rest.strip_prefix('/')) {
        return Ok(by_link(accounts, request.method(), secret).await.unwrap_or_else(|refused| {
            // A person reads it, and not a program.
            let mut answer = typed("text/plain; charset=utf-8", whole(refused.message));
            *answer.status_mut() = refused.status;
            answer
        }));
    }
    if let Some(mark) = path.strip_prefix(HERE).and_then(|rest| rest.strip_prefix('/')) {
        return if accounts.has_mark(mark).await? { Ok(ok(&())) } else { Err(Refused::not_found("this is not known here")) };
    }
    match (request.method().as_str(), path.as_str()) {
        ("GET", ABOUT) => {
            let sign_in = accounts.ways.values().map(|(way, _)| way.clone()).collect();
            let on = accounts.on.clone();
            let minutes =
                accounts.limits.minutes.map(|proven| Minutes { proven, start: accounts.limits.of(false).unwrap_or(proven) });
            Ok(json(StatusCode::OK, &About { version: OWN.into(), oldest: OLDEST.into(), on, sign_in, minutes }))
        }
        ("GET", OPENAPI) => Ok(typed("application/json", whole(include_str!("../openapi.json")))),
        ("POST", TOKENS) => Ok(json(StatusCode::OK, &accounts.claim(&body(request).await?).await?)),
        ("POST", OWNER) => Ok(ok(&accounts.command_by_link(&body::<Linked>(request).await?.secret).await?)),
        ("POST", CLOCK) if accounts.clock == Clock::Outside => {
            accounts.clear_rest().await?;
            accounts.tick_from_outside().await?;
            accounts.tell_all().await?;
            Ok(json(StatusCode::OK, &()))
        }
        ("POST", JOBS) => Ok(ok(&accounts.begin_job(body(request).await?).await?)),
        ("DELETE", TOKENS) => {
            accounts.end(token(accounts, &request)?).await?;
            let mut answer = json(StatusCode::OK, &());
            if cookie(&request, &accounts.cookie_name(SESSION)).is_some() {
                take(&mut answer, &accounts.cookie(SESSION, "", 0))?;
            }
            Ok(answer)
        }
        _ => for_somebody(accounts, request, &path).await,
    }
}

async fn events(
    accounts: &Arc<Accounts>,
    key: &KeyFor,
    id: &str,
    request: Request<Incoming>,
) -> std::result::Result<Answer, Refused> {
    let from = number(&query(&request), "from")?.unwrap_or_default();
    let text = part(request).await?;
    let text = str::from_utf8(&text).map_err(|_| Refused::invalid("events are lines of JSON"))?;
    Ok(ok(&accounts.hear(key, id, from, text).await?))
}

/// The runs, for people and for keys.
async fn reading(
    accounts: &Arc<Accounts>,
    reader: Reader,
    parts: &[&str],
    request: &Request<Incoming>,
) -> std::result::Result<Answer, Refused> {
    match parts {
        ["accounts", account, "runs"] => {
            let query = query(request);
            let limit = number(&query, "limit")?.unwrap_or(20).clamp(1, 100);
            let project = query.get("project").map(String::as_str).filter(|project| !project.is_empty());
            Ok(ok(&accounts.runs(&reader, account, number(&query, "before")?, limit, project).await?))
        }
        ["accounts", account, "tests"] => {
            let query = query(request);
            let given = |name: &str| query.get(name).map(String::as_str).filter(|given| !given.is_empty());
            let runs = number(&query, "runs")?.unwrap_or(50).clamp(1, 50);
            let wanted = Wanted { project: given("project"), branch: given("branch"), test: given("test"), runs };
            Ok(ok(&accounts.tests(&reader, account, wanted).await?))
        }
        ["runs", id] => Ok(ok(&accounts.run(&reader, id).await?)),
        ["runs", id, "text"] => Ok(typed("text/plain; charset=utf-8", whole(accounts.text(&reader, id).await?.into_bytes()))),
        ["runs", id, "events"] => {
            let from = number(&query(request), "from")?.unwrap_or_default();
            Ok(lines(Arc::clone(accounts).follow(reader, (*id).to_owned(), from).await?))
        }
        ["runs", id, "pictures", name] => {
            let bytes = accounts.picture(&reader, id, name).await?;
            let kind = if name.ends_with(".png") { "image/png" } else { "image/jpeg" };
            Ok(typed(kind, whole(bytes)))
        }
        _ => Err(Refused::not_found("there is no such address")),
    }
}

/// A message of a coding agent.
async fn for_agent(accounts: &Accounts, reader: &Reader, request: Request<Incoming>) -> std::result::Result<Answer, Refused> {
    if request.method() != Method::POST {
        // An agent asks with GET whether it can listen here, and goes on without.
        let message = "send each message with POST".into();
        return Err(Refused { status: StatusCode::METHOD_NOT_ALLOWED, message });
    }
    let answer = accounts.tell_agent(reader, &read(request, LARGEST, PATIENCE).await?).await?;
    Ok(answer.map_or_else(
        || {
            let mut heard = Response::new(whole(Bytes::new()));
            *heard.status_mut() = StatusCode::ACCEPTED;
            heard
        },
        |answer| ok(&answer),
    ))
}

/// What a key gets, or a job.
async fn for_key(
    accounts: &Arc<Accounts>,
    key: KeyFor,
    parts: &[&str],
    request: Request<Incoming>,
) -> std::result::Result<Answer, Refused> {
    match (request.method().as_str(), parts) {
        ("GET", ["key"]) => Ok(ok(&key)),
        (_, ["mcp"]) => for_agent(accounts, &Reader::Project(Box::new(key)), request).await,
        ("POST", ["runs"]) => Ok(ok(&accounts.begin_run(&key, body(request).await?).await?)),
        ("POST", ["runs", id, "events"]) => events(accounts, &key, id, request).await,
        ("POST", ["runs", id, "token"]) => Ok(ok(&accounts.let_tell(&key, id).await?)),
        ("PUT", ["runs", id, "pictures", name]) => Ok(ok(&accounts.take_picture(&key, id, name, &part(request).await?).await?)),
        ("POST", ["runs", id, "stop"]) => Ok(ok(&accounts.stop_own_run(&key, id).await?)),
        ("POST", ["runs", id, "reach"]) => Ok(ok(&accounts.reach(&key, id).await?)),
        ("POST", ["runs", id, "shells"]) => {
            let Start { command, .. } = body(request).await?;
            Ok(lines(accounts.shell(&key, id, command).await?))
        }
        ("POST", ["runs", id, "shells", name]) => {
            Ok(ok(&accounts.write_to_shell(&key, id, name, part(request).await?.into()).await?))
        }
        (
            "GET",
            ["accounts", _, "runs" | "tests"] | ["runs", _] | ["runs", _, "text" | "events"] | ["runs", _, "pictures", _],
        ) => reading(accounts, Reader::Project(Box::new(key)), parts, &request).await,
        _ => Err(Refused::forbidden("a key is only for the runs of its project")),
    }
}

/// What only somebody gets who is signed in.
async fn for_somebody(accounts: &Arc<Accounts>, request: Request<Incoming>, path: &str) -> std::result::Result<Answer, Refused> {
    let method = request.method().clone();
    let parts: Vec<_> = path.strip_prefix("/v1/").unwrap_or_default().split('/').collect();
    if !matches!(parts[0], "me" | "key" | "accounts" | "invitations" | "runs" | "mcp") {
        return Err(Refused::not_found(format!("there is no {method} {path}")));
    }
    let token = token(accounts, &request)?;
    if token.starts_with(TELLER) {
        let (key, its) = accounts.teller(token).await?;
        return match (method.as_str(), parts.as_slice()) {
            ("POST", ["runs", id, "events"]) if *id == its => events(accounts, &key, id, request).await,
            ("PUT", ["runs", id, "pictures", name]) if *id == its => {
                Ok(ok(&accounts.take_picture(&key, id, name, &part(request).await?).await?))
            }
            ("GET", ["runs", id, "pack"]) if *id == its => Ok(ok(&accounts.pack(&key).await?)),
            ("PUT", ["runs", id, "pack"]) if *id == its => Ok(ok(&accounts.take_pack(&key, id, body(request).await?).await?)),
            ("GET", ["runs", id, "pack", pack, number]) if *id == its => {
                Ok(typed("application/octet-stream", whole(accounts.piece(&key, pack, number).await?)))
            }
            ("PUT", ["runs", id, "pack", pack, number]) if *id == its => {
                Ok(ok(&accounts.take_piece(&key, id, pack, number, &part(request).await?).await?))
            }
            _ => Err(Refused::forbidden("this key can only tell what happens in one run")),
        };
    }
    if token.starts_with(KEY) || token.starts_with(JOB) {
        let key = if token.starts_with(JOB) { accounts.job(token).await? } else { accounts.key(token).await? };
        // Agents only read, though each of their messages comes with POST.
        let is_reading = method == Method::GET || parts == ["mcp"];
        if key.reads && !is_reading {
            return Err(Refused::forbidden("this key can only read"));
        }
        if !is_reading {
            return for_key(accounts, key, &parts, request).await;
        }
        let pace = accounts.pace(token).await?;
        let answered = if pace.is_over() {
            let (most, next) = (accounts.limits.requests, pace.next);
            Err(Refused {
                status: StatusCode::TOO_MANY_REQUESTS,
                message: format!("a key can read {most} times in a minute. Ask again in {next} seconds"),
            })
        } else {
            for_key(accounts, key, &parts, request).await
        };
        let mut answer = answered.unwrap_or_else(refusal);
        pace.tell(answer.headers_mut());
        return Ok(answer);
    }
    let me = accounts.who(token).await?;
    if parts == ["mcp"] {
        return for_agent(accounts, &Reader::Somebody(me), request).await;
    }
    match (method.as_str(), parts.as_slice()) {
        ("GET", ["me"]) => Ok(ok(&accounts.me(me).await?)),
        ("POST", ["accounts"]) => Ok(ok(&accounts.make_team(&me, body(request).await?).await?)),
        ("DELETE", ["accounts", account]) => Ok(ok(&accounts.end_team(&me, account).await?)),
        ("GET", ["accounts", account, "repositories"]) => Ok(ok(&accounts.repositories(&me, account).await?)),
        ("POST", ["accounts", account, "repositories"]) => Ok(ok(&accounts.allow(&me, account, body(request).await?).await?)),
        ("DELETE", ["accounts", account, "repositories", name @ ..]) => {
            Ok(ok(&accounts.disallow(&me, account, &name.join("/")).await?))
        }
        (
            "GET",
            ["accounts", _, "runs" | "tests"] | ["runs", _] | ["runs", _, "text" | "events"] | ["runs", _, "pictures", _],
        ) => reading(accounts, Reader::Somebody(me), &parts, &request).await,
        ("GET", ["accounts", account, "usage"]) => Ok(ok(&accounts.usage(&me, account).await?)),
        ("GET", ["accounts", account, "fixes"]) => Ok(ok(&accounts.fixes(&me, account).await?)),
        ("POST", ["runs", id, "stop"]) => Ok(ok(&accounts.stop_run(&me, id).await?)),
        ("DELETE", ["runs", id]) => Ok(ok(&accounts.end_run(&me, id).await?)),
        ("GET", ["accounts", account, "members"]) => Ok(ok(&accounts.people(&me, account).await?)),
        ("PATCH", ["accounts", account, "members", person]) => {
            Ok(ok(&accounts.set_role(&me, account, person, body::<NewRole>(request).await?.role).await?))
        }
        ("DELETE", ["accounts", account, "members", person]) => Ok(ok(&accounts.remove(&me, account, person).await?)),
        ("POST", ["accounts", account, "invitations"]) => Ok(ok(&accounts.invite(&me, account, body(request).await?).await?)),
        ("DELETE", ["accounts", account, "invitations", id]) => Ok(ok(&accounts.uninvite(&me, account, id).await?)),
        ("GET", ["accounts", account, "projects"]) => Ok(ok(&accounts.projects(&me, account).await?)),
        ("POST", ["accounts", account, "projects"]) => Ok(ok(&accounts.make_project(&me, account, body(request).await?).await?)),
        ("PATCH", ["accounts", account, "projects", project]) => {
            Ok(ok(&accounts.change_project(&me, account, project, body(request).await?).await?))
        }
        ("DELETE", ["accounts", account, "projects", project]) => Ok(ok(&accounts.end_project(&me, account, project).await?)),
        ("GET", ["accounts", account, "projects", project, "webhooks"]) => {
            Ok(ok(&accounts.webhooks(&me, account, project).await?))
        }
        ("POST", ["accounts", account, "projects", project, "webhooks"]) => {
            Ok(ok(&accounts.make_webhook(&me, account, project, body(request).await?).await?))
        }
        ("DELETE", ["accounts", account, "projects", project, "webhooks", id]) => {
            Ok(ok(&accounts.end_webhook(&me, account, project, id).await?))
        }
        ("GET", ["accounts", account, "projects", project, "webhooks", id, "deliveries"]) => {
            let query = query(&request);
            let limit = number(&query, "limit")?.unwrap_or(20).clamp(1, 100);
            let after = query.get("after").map(String::as_str);
            Ok(ok(&accounts.deliveries(&me, [account, project, id], after, limit).await?))
        }
        ("POST", ["accounts", account, "projects", project, "webhooks", id, "deliveries", delivery, "again"]) => {
            Ok(ok(&accounts.deliver_again(&me, [account, project, id], delivery).await?))
        }
        ("GET", ["accounts", account, "keys"]) => Ok(ok(&accounts.keys(&me, account).await?)),
        ("POST", ["accounts", account, "keys"]) => Ok(ok(&accounts.make_key(&me, account, body(request).await?).await?)),
        ("DELETE", ["accounts", account, "keys", id]) => Ok(ok(&accounts.withdraw(&me, account, id).await?)),
        ("GET", ["invitations", account, secret]) => Ok(ok(&accounts.invited(account, secret).await?)),
        ("POST", ["invitations", account, secret]) => Ok(ok(&accounts.join(&me, account, secret).await?)),
        (method, _) => Err(Refused::not_found(format!("there is no {method} {path}"))),
    }
}

fn ok(value: &impl Serialize) -> Answer {
    json(StatusCode::OK, value)
}

fn json(status: StatusCode, value: &impl Serialize) -> Answer {
    let mut answer = typed("application/json", whole(serde_json::to_vec(value).unwrap_or_default()));
    *answer.status_mut() = status;
    answer
}

fn typed(kind: &'static str, body: UnsyncBoxBody<Bytes, Infallible>) -> Answer {
    let mut answer = Response::new(body);
    answer.headers_mut().insert(CONTENT_TYPE, HeaderValue::from_static(kind));
    // What it is was said by whoever sent it, and no browser is to guess.
    answer.headers_mut().insert(X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    answer
}

/// Lines that go out as they come.
fn lines(lines: impl Stream<Item = String> + Send + 'static) -> Answer {
    let frames = lines.map(|lines| Ok(Frame::data(Bytes::from(lines))));
    typed("application/x-ndjson", StreamBody::new(frames).boxed_unsync())
}

/// A body that is there already.
pub fn whole(bytes: impl Into<Bytes>) -> UnsyncBoxBody<Bytes, Infallible> {
    Full::new(bytes.into()).boxed_unsync()
}

/// The page that a link for the owner opens, and what its button does.
async fn by_link(accounts: &Accounts, method: &Method, secret: &str) -> std::result::Result<Answer, Refused> {
    match *method {
        Method::GET => {
            accounts.is_link(secret).await?;
            let mut answer = typed("text/html; charset=utf-8", whole(owner::PAGE));
            // Nobody can show it in a page of their own, to have the button pressed.
            let policy =
                "default-src 'none'; style-src 'unsafe-inline'; form-action 'self'; frame-ancestors 'none'; base-uri 'none'";
            answer.headers_mut().insert(CONTENT_SECURITY_POLICY, HeaderValue::from_static(policy));
            Ok(answer)
        }
        Method::POST => {
            let cookie = accounts.browser_by_link(secret).await?;
            sent_to(&Going { url: accounts.page("/").into(), cookie: Some(cookie) })
        }
        _ => Err(Refused::not_found("a link is only to be opened")),
    }
}

fn sent_to(going: &Going) -> std::result::Result<Answer, Refused> {
    let mut answer = Response::new(whole(Bytes::new()));
    *answer.status_mut() = StatusCode::FOUND;
    answer.headers_mut().insert(LOCATION, going.url.parse().map_err(|error| Refused::broken(&error))?);
    if let Some(cookie) = &going.cookie {
        take(&mut answer, cookie)?;
    }
    Ok(answer)
}

/// Has the browser keep a cookie.
fn take(answer: &mut Answer, cookie: &str) -> std::result::Result<(), Refused> {
    answer.headers_mut().insert(SET_COOKIE, cookie.parse().map_err(|error| Refused::broken(&error))?);
    Ok(())
}

fn query(request: &Request<Incoming>) -> BTreeMap<String, String> {
    form_urlencoded::parse(request.uri().query().unwrap_or_default().as_bytes()).into_owned().collect()
}

fn number<T: FromStr>(query: &BTreeMap<String, String>, name: &str) -> std::result::Result<Option<T>, Refused> {
    let given = query.get(name).map(|given| given.parse());
    given.transpose().map_err(|_| Refused::invalid(format!("`{name}` has to be a number")))
}

fn leaving(mut query: BTreeMap<String, String>) -> std::result::Result<Leaving, Refused> {
    let port = query.get("port").and_then(|port| port.parse().ok()).filter(|port| *port != 0);
    let challenge = query.remove("challenge").filter(|challenge| challenge.len() == 43);
    match (port, challenge) {
        (Some(port), Some(challenge)) => Ok(Leaving { port, challenge }),
        _ => Err(Refused::invalid("this address is for `everytest login`, which adds what is missing here")),
    }
}

fn cookie<'a>(request: &'a Request<Incoming>, name: &str) -> Option<&'a str> {
    let headers = request.headers().get_all(COOKIE).iter().filter_map(|header| header.to_str().ok());
    let mut cookies = headers.flat_map(|header| header.split(';')).filter_map(|cookie| cookie.trim().split_once('='));
    cookies.find(|(known, _)| *known == name).map(|(_, value)| value)
}

/// What somebody proves with who they are. A browser adds its cookie to whatever a page of somebody else has it ask for, so from
/// there it counts only for reading.
fn token<'a>(accounts: &Accounts, request: &'a Request<Incoming>) -> std::result::Result<&'a str, Refused> {
    let header = |name| request.headers().get(name).and_then(|header| header.to_str().ok());
    if let Some(token) = header(AUTHORIZATION).and_then(|header| header.strip_prefix("Bearer ")) {
        return Ok(token);
    }
    let session = cookie(request, &accounts.cookie_name(SESSION))
        .ok_or_else(|| Refused::unauthorized("you are not signed in here. Run `everytest login`"))?;
    if request.method() != Method::GET && header(ORIGIN) != Some(&*accounts.address.origin().ascii_serialization()) {
        return Err(Refused::forbidden("this came from a page of somebody else"));
    }
    Ok(session)
}

async fn body<T: DeserializeOwned>(request: Request<Incoming>) -> std::result::Result<T, Refused> {
    let body = read(request, LARGEST, PATIENCE).await?;
    serde_json::from_slice(&body).map_err(|error| Refused::invalid(format!("the request is wrong: {error}")))
}

/// Events or a picture of a run.
async fn part(request: Request<Incoming>) -> std::result::Result<Bytes, Refused> {
    read(request, api::LARGEST, PATIENCE_FOR_PART).await
}

async fn read(request: Request<Incoming>, largest: usize, patience: Duration) -> std::result::Result<Bytes, Refused> {
    let body = Limited::new(request.into_body(), largest).collect();
    let Ok(body) = tokio::time::timeout(patience, body).await else {
        let seconds = patience.as_secs();
        return Err(Refused::invalid(format!("the request is too slow: it was not here after {seconds} seconds")));
    };
    match body {
        Ok(body) => Ok(body.to_bytes()),
        Err(error) if error.is::<LengthLimitError>() => {
            Err(Refused::invalid(format!("the request is too large: {largest} bytes are the most")))
        }
        Err(error) => Err(Refused::invalid(format!("the request broke off: {error}"))),
    }
}
