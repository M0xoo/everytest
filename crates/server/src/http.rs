//! Answers the requests.

use std::{collections::BTreeMap, convert::Infallible, path::Path, sync::Arc, time::Duration};

use everytest_engine::{Error, Result};
use everytest_protocol::{PluginError, sign_in};
use http_body_util::{BodyExt, Full, Limited};
use hyper::{
    Method, Request, Response, StatusCode,
    body::{Bytes, Incoming},
    header::{AUTHORIZATION, CACHE_CONTROL, CONTENT_TYPE, LOCATION, REFERRER_POLICY},
    server::conn::http1,
    service::service_fn,
};
use hyper_util::rt::{TokioIo, TokioTimer};
use serde::{Serialize, de::DeserializeOwned};
use tokio::net::TcpListener;
use url::{Url, form_urlencoded};

use crate::{
    accounts::Accounts,
    api::{ABOUT, About, Leaving, ME, Refusal, SIGN_IN, SIGNED_IN, TOKENS},
    config,
    store::{Opened, Store},
    web,
};

/// How large a request may be.
const LARGEST: usize = 64 * 1024;
/// How long somebody may take to say what they want.
const PATIENCE: Duration = Duration::from_secs(20);

/// Why a request gets no for an answer.
pub struct Refused {
    status: StatusCode,
    message: String,
}

impl Refused {
    pub fn invalid(message: impl Into<String>) -> Self {
        Self { status: StatusCode::BAD_REQUEST, message: message.into() }
    }

    pub fn unauthorized(message: impl Into<String>) -> Self {
        Self { status: StatusCode::UNAUTHORIZED, message: message.into() }
    }

    pub fn not_found(message: impl Into<String>) -> Self {
        Self { status: StatusCode::NOT_FOUND, message: message.into() }
    }

    /// Only who runs the server gets to know more.
    fn broken(problem: &impl std::fmt::Display) -> Self {
        eprintln!("  ! {problem}");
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

type Answer = Response<Full<Bytes>>;

/// Runs the server that the file `config` describes, until it is interrupted.
pub async fn serve(config: &Path) -> Result<()> {
    let config = config::read(config)?;
    let listening = |source| Error::Io { context: format!("cannot listen on {}", config.listen), source };
    let listener = TcpListener::bind(config.listen).await.map_err(listening)?;
    let here = format!("http://{}", listener.local_addr().map_err(listening)?);
    let address = match config.address {
        Some(address) => address,
        None if config.listen.ip().is_loopback() => Url::parse(&here).map_err(|error| Error::Setup(error.to_string()))?,
        None => {
            return Err(Error::Setup("`address` has to say how others reach this server, such as https://tests.acme.com".into()));
        }
    };
    let store = Store::open(config.store, &config.directory).await?;
    let mut ways = BTreeMap::new();
    for (name, chosen) in config.sign_in {
        ways.insert(name, Opened::open(chosen, sign_in::KIND, &config.directory).await?);
    }
    let accounts = Arc::new(Accounts { store, ways, address });
    println!("  listening on {here}");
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

async fn answer(accounts: &Accounts, request: Request<Incoming>) -> Answer {
    let mut answer =
        route(accounts, request).await.unwrap_or_else(|refused| json(refused.status, &Refusal { error: refused.message }));
    // Addresses and answers have secrets in them.
    answer.headers_mut().entry(CACHE_CONTROL).or_insert("no-store".parse().expect("is a header"));
    answer.headers_mut().insert(REFERRER_POLICY, "no-referrer".parse().expect("is a header"));
    answer
}

async fn route(accounts: &Accounts, request: Request<Incoming>) -> std::result::Result<Answer, Refused> {
    let path = request.uri().path().to_owned();
    if request.method() == Method::GET {
        if let Some(way) = path.strip_prefix(SIGN_IN) {
            return sent_to(&accounts.leave(way, leaving(&request)?).await?);
        }
        if let Some(way) = path.strip_prefix(SIGNED_IN) {
            return sent_to(&accounts.come_back(way, query(&request)).await?);
        }
        if path != ABOUT
            && !path.starts_with("/v1/")
            && let Some(page) = web::answer(&path)
        {
            return Ok(page);
        }
    }
    match (request.method().as_str(), path.as_str()) {
        ("GET", ABOUT) => {
            let sign_in = accounts.ways.keys().cloned().collect();
            Ok(json(StatusCode::OK, &About { version: env!("CARGO_PKG_VERSION").into(), sign_in }))
        }
        ("GET", ME) => Ok(json(StatusCode::OK, &accounts.who(token(&request)?).await?)),
        ("POST", TOKENS) => Ok(json(StatusCode::OK, &accounts.claim(&body(request).await?).await?)),
        ("DELETE", TOKENS) => {
            accounts.end(token(&request)?).await?;
            Ok(json(StatusCode::OK, &()))
        }
        (method, path) => Err(Refused::not_found(format!("there is no {method} {path}"))),
    }
}

fn json(status: StatusCode, value: &impl Serialize) -> Answer {
    let mut answer = Response::new(Full::from(serde_json::to_vec(value).unwrap_or_default()));
    *answer.status_mut() = status;
    answer.headers_mut().insert(CONTENT_TYPE, "application/json".parse().expect("is a header"));
    answer
}

fn sent_to(url: &str) -> std::result::Result<Answer, Refused> {
    let mut answer = Response::new(Full::default());
    *answer.status_mut() = StatusCode::FOUND;
    answer.headers_mut().insert(LOCATION, url.parse().map_err(|error| Refused::broken(&error))?);
    Ok(answer)
}

fn query(request: &Request<Incoming>) -> BTreeMap<String, String> {
    form_urlencoded::parse(request.uri().query().unwrap_or_default().as_bytes()).into_owned().collect()
}

fn leaving(request: &Request<Incoming>) -> std::result::Result<Leaving, Refused> {
    let mut query = query(request);
    let port = query.get("port").and_then(|port| port.parse().ok()).filter(|port| *port != 0);
    let challenge = query.remove("challenge").filter(|challenge| challenge.len() == 43);
    match (port, challenge) {
        (Some(port), Some(challenge)) => Ok(Leaving { port, challenge }),
        _ => Err(Refused::invalid("this address is for `everytest login`, which adds what is missing here")),
    }
}

fn token(request: &Request<Incoming>) -> std::result::Result<&str, Refused> {
    let header = request.headers().get(AUTHORIZATION).and_then(|header| header.to_str().ok());
    let token = header.and_then(|header| header.strip_prefix("Bearer "));
    token.ok_or_else(|| Refused::unauthorized("you are not signed in here. Run `everytest login`"))
}

async fn body<T: DeserializeOwned>(request: Request<Incoming>) -> std::result::Result<T, Refused> {
    let read = tokio::time::timeout(PATIENCE, Limited::new(request.into_body(), LARGEST).collect()).await;
    let body =
        read.ok().and_then(std::result::Result::ok).ok_or_else(|| Refused::invalid("the request is too large or too slow"))?;
    serde_json::from_slice(&body.to_bytes()).map_err(|error| Refused::invalid(format!("the request is wrong: {error}")))
}
