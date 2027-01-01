//! What the command asks a server.

use std::{
    collections::BTreeMap,
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};

use everytest_engine::{Error, Result, trust::settings};
use reqwest::{Client, Method, RequestBuilder};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
    process::Command,
    time::timeout,
};
use url::Url;

use crate::{
    api::{ABOUT, About, Allow, Claim, Linked, OWNER, Refusal, Repository, SIGN_IN, TOKENS, Token},
    checkup::reason,
    config::is_safe,
    jobs::is_repository,
    secret::{hash, random},
    versions::{AGENT, Versions},
};

/// How long somebody may take to sign in.
const SIGNING_IN: Duration = Duration::from_secs(10 * 60);
const PATIENCE: Duration = Duration::from_secs(30);

/// Where this user is signed in, by the address of the server.
#[derive(Default, Serialize, Deserialize)]
pub struct Known(BTreeMap<String, Entry>);

#[derive(Serialize, Deserialize)]
struct Entry {
    name: String,
    token: String,
}

pub struct Server {
    pub http: Client,
    pub address: String,
    pub versions: Versions,
}

impl Server {
    pub fn at(address: &str) -> Result<Self> {
        let wrong = |problem: &str| Error::Setup(format!("{address} {problem}"));
        let url = Url::parse(address).map_err(|_| wrong("is not the address of a server, such as https://tests.acme.com"))?;
        if !is_safe(&url) {
            return Err(wrong("has to begin with https://, as your token is sent there"));
        }
        // A token does not follow to another address.
        let http = Client::builder().user_agent(AGENT).timeout(PATIENCE).redirect(reqwest::redirect::Policy::none()).build();
        let http = http.map_err(|error| Error::Setup(error.to_string()))?;
        Ok(Self { http, address: url.as_str().trim_end_matches('/').to_owned(), versions: Versions::default() })
    }

    pub fn request(&self, method: Method, path: &str) -> RequestBuilder {
        self.http.request(method, format!("{}{path}", self.address))
    }

    async fn ask<T: DeserializeOwned>(&self, request: RequestBuilder) -> Result<T> {
        let failed = |error: reqwest::Error| Error::Setup(format!("cannot reach {}: {}", self.address, reason(&error)));
        let answer = request.send().await.map_err(failed)?;
        let status = answer.status();
        let hint = self.versions.hear(&self.address, &answer);
        let body = answer.bytes().await.map_err(failed)?;
        if !status.is_success() {
            let refusal =
                serde_json::from_slice(&body).map_or_else(|_| format!("it answered {status}"), |refusal: Refusal| refusal.error);
            return Err(Error::Setup(format!("{}: {refusal}{hint}", self.address)));
        }
        let odd = |error| Error::Setup(format!("{} does not answer like a server of EveryTest: {error}", self.address));
        serde_json::from_slice(&body).map_err(odd)
    }
}

/// The server that is meant when only one is known.
pub fn chosen(server: Option<&str>, known: &Known) -> Result<String> {
    match (server, known.0.keys().collect::<Vec<_>>().as_slice()) {
        (Some(server), _) => Ok(server.to_owned()),
        (None, [only]) => Ok((*only).clone()),
        (None, []) => Err(Error::Setup(
            "say which server with --server or EVERYTEST_SERVER, such as --server https://tests.acme.com".into(),
        )),
        (None, several) => {
            let several: Vec<_> = several.iter().map(|server| server.as_str()).collect();
            Err(Error::Setup(format!("say which server with --server: {}", several.join(", "))))
        }
    }
}

/// Signs in through the browser, and keeps the token for this user.
pub async fn login(server: Option<&str>, with: Option<&str>) -> Result<()> {
    let file = file()?;
    let server = Server::at(&chosen(server, &read(&file)?)?)?;
    let about: About = server.ask(server.request(Method::GET, ABOUT)).await?;
    let offered: Vec<_> = about.sign_in.into_iter().map(|way| way.id).collect();
    let ways = offered.join(", ");
    let way = match (with, offered.as_slice()) {
        (Some(with), ways) if ways.iter().any(|way| way == with) => with,
        (_, []) => {
            let link = "`everytest server link` there makes one, for `everytest login --link`";
            return Err(Error::Setup(format!("{} has no way to sign in yet but a link for its owner: {link}", server.address)));
        }
        (Some(with), _) => return Err(Error::Setup(format!("{} has no {with} to sign in with, only {ways}", server.address))),
        (None, [only]) => only,
        (None, _) => return Err(Error::Setup(format!("say how to sign in: --with and one of {ways}"))),
    };

    let listening = |source| Error::Io { context: "cannot listen for the browser".into(), source };
    let listener = TcpListener::bind("127.0.0.1:0").await.map_err(listening)?;
    let port = listener.local_addr().map_err(listening)?.port();
    let secret = random()?;
    let page = format!("{}{SIGN_IN}{way}?port={port}&challenge={}", server.address, hash(&secret));
    println!("  Sign in here, if your browser does not open by itself:\n\n    {page}\n");
    browse(&page);
    let late = |_| Error::Setup("nobody signed in within 10 minutes".into());
    let code = timeout(SIGNING_IN, wait(&listener)).await.map_err(late)??;

    sign_in(&server, TOKENS, &Claim { code, secret }).await
}

/// Signs in with the link that whoever runs the server got, and keeps the token for this user.
pub async fn login_by_link(link: &str) -> Result<()> {
    let wrong = || Error::Setup("this is not a link of `everytest server link`".into());
    let (address, secret) = link.trim().split_once(OWNER).ok_or_else(wrong)?;
    let secret = secret.strip_prefix('/').ok_or_else(wrong)?.to_owned();
    sign_in(&Server::at(address)?, OWNER, &Linked { secret }).await
}

/// Gives the server what proves who somebody is, and keeps the token that it answers.
async fn sign_in(server: &Server, path: &str, proof: &impl Serialize) -> Result<()> {
    let proof = serde_json::to_vec(proof).map_err(|error| Error::Setup(error.to_string()))?;
    let request = server.request(Method::POST, path).header("content-type", "application/json").body(proof);
    let Token { token, name } = server.ask(request).await?;
    let file = file()?;
    let mut known = read(&file)?;
    known.0.insert(server.address.clone(), Entry { name: name.clone(), token });
    write(&file, &known)?;
    println!("  signed in to {} as {name}", server.address);
    Ok(())
}

/// Forgets the token, here and on the server.
pub async fn logout(server: Option<&str>) -> Result<()> {
    let file = file()?;
    let mut known = read(&file)?;
    let server = Server::at(&chosen(server, &known)?)?;
    let Some(entry) = known.0.remove(&server.address) else {
        println!("  you are not signed in to {}", server.address);
        return Ok(());
    };
    write(&file, &known)?;
    let ended: Result<()> = server.ask(server.request(Method::DELETE, TOKENS).bearer_auth(entry.token)).await;
    ended.map_err(|error| Error::Setup(format!("signed out on this computer only, as the server did not hear it: {error}")))?;
    println!("  signed out of {}", server.address);
    Ok(())
}

/// Prints what became of the run whose page has this address.
pub async fn show(address: &str) -> Result<()> {
    let no_page = || Error::Setup(format!("{address} is not the address of a run, such as https://tests.acme.com/runs/r_…"));
    // The link to one of its tests has more behind it.
    let page = address.split(['?', '#']).next().unwrap_or_default();
    let (place, id) = page.trim_end_matches('/').rsplit_once("/runs/").ok_or_else(no_page)?;
    if id.is_empty() || !id.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-')) {
        return Err(no_page());
    }
    let server = Server::at(place)?;
    // A key only goes to the server that it is for, whoever wrote the address.
    let variable = |name| std::env::var(name).ok().filter(|value: &String| !value.is_empty());
    let named = variable("EVERYTEST_SERVER").and_then(|named| Server::at(&named).ok());
    let key = variable("EVERYTEST_KEY").filter(|_| named.is_some_and(|named| named.address == server.address));
    let token = || read(&file().ok()?).ok()?.0.remove(&server.address).map(|entry| entry.token);
    let is_key = key.is_some();
    let proof = key.or_else(token).ok_or_else(|| {
        let how = "`everytest login --server`, or EVERYTEST_SERVER and EVERYTEST_KEY with a key of its project";
        Error::Setup(format!("nothing here opens {}: use {how}", server.address))
    })?;
    let request = server.request(Method::GET, &format!("/v1/runs/{id}/text")).bearer_auth(proof);
    let failed =
        |error: reqwest::Error| Error::Setup(format!("cannot reach {}: {}", server.address, reason(&error.without_url())));
    let answer = request.send().await.map_err(failed)?;
    let hint = server.versions.hear(&server.address, &answer);
    if !answer.status().is_success() {
        let status = answer.status();
        let said = answer.bytes().await.unwrap_or_default();
        let refusal = serde_json::from_slice(&said).map_or_else(|_| format!("it answered {status}"), |Refusal { error }| error);
        // The server does not say that there is one, to whoever may not see it.
        let whose = if is_key && status == reqwest::StatusCode::NOT_FOUND {
            ". A key only opens the runs of its own project"
        } else {
            ""
        };
        return Err(Error::Setup(format!("{}: {refusal}{whose}{hint}", server.address)));
    }
    let text = answer.text().await.map_err(failed)?;
    if text.trim().is_empty() {
        return Err(Error::Setup(format!("{} does not answer like a server of EveryTest", server.address)));
    }
    print!("{text}");
    Ok(())
}

/// The server, what this user shows there, and the account `to`, or the only one that this user has.
async fn account(server: Option<&str>, to: Option<String>) -> Result<(Server, String, String)> {
    #[derive(Deserialize)]
    struct Me {
        accounts: Vec<One>,
    }
    #[derive(Deserialize)]
    struct One {
        id: String,
    }
    let known = read(&file()?)?;
    let server = Server::at(&chosen(server, &known)?)?;
    let entry = known.0.get(&server.address);
    let entry =
        entry.ok_or_else(|| Error::Setup(format!("you are not signed in to {}. Run `everytest login`", server.address)))?;
    let token = entry.token.clone();
    let to = match to {
        Some(to) => to,
        None => {
            let me: Me = server.ask(server.request(Method::GET, "/v1/me").bearer_auth(&token)).await?;
            match me.accounts.as_slice() {
                [only] => only.id.clone(),
                several => {
                    let several: Vec<_> = several.iter().map(|account| account.id.as_str()).collect();
                    return Err(Error::Setup(format!("say for which account with --to: {}", several.join(", "))));
                }
            }
        }
    };
    Ok((server, token, to))
}

/// Lets the CI jobs of a repository send runs to an account.
pub async fn allow(server: Option<&str>, repository: String, to: Option<String>, way: Option<String>) -> Result<()> {
    let (server, token, to) = account(server, to).await?;
    let allow = serde_json::to_vec(&Allow { name: repository, way }).map_err(|error| Error::Setup(error.to_string()))?;
    let request = server.request(Method::POST, &format!("/v1/accounts/{to}/repositories"));
    let request = request.bearer_auth(token).header("content-type", "application/json").body(allow);
    let Repository { name, way, until, .. } = server.ask(request).await?;
    println!("  CI jobs of {name} on {way} can send runs to {to}");
    if until.is_some() {
        println!("  The first one has to come within 7 days, or you allow it again");
    }
    Ok(())
}

/// Takes that back.
pub async fn disallow(server: Option<&str>, repository: &str, to: Option<String>) -> Result<()> {
    let (server, token, to) = account(server, to).await?;
    if !is_repository(repository) {
        return Err(Error::Setup(format!("{repository:?} is no repository, such as acme/shop")));
    }
    let request = server.request(Method::DELETE, &format!("/v1/accounts/{to}/repositories/{repository}"));
    // A server from before January 2027 does not say where.
    let ways = server.ask::<Option<Vec<String>>>(request.bearer_auth(token)).await?.unwrap_or_default();
    let on = if ways.is_empty() { String::new() } else { format!(" on {}", ways.join(" and ")) };
    println!("  CI jobs of {repository}{on} can not send runs to {to} any more");
    Ok(())
}

/// Shows the repositories whose jobs get in.
pub async fn allowed(server: Option<&str>, to: Option<String>) -> Result<()> {
    let (server, token, to) = account(server, to).await?;
    let request = server.request(Method::GET, &format!("/v1/accounts/{to}/repositories"));
    let all: Vec<Repository> = server.ask(request.bearer_auth(token)).await?;
    if all.is_empty() {
        println!("  {to} allows no repository");
    }
    for Repository { name, way, by, until, .. } in all {
        let waits = if until.is_some() { ", no job of it came yet" } else { "" };
        println!("  {name} on {way}, allowed by {by}{waits}");
    }
    Ok(())
}

/// Opens a page in the browser. If that fails, the address is on the screen.
fn browse(page: &str) {
    let mut command = if cfg!(target_os = "macos") {
        Command::new("open")
    } else if cfg!(windows) {
        let mut command = Command::new("rundll32");
        command.arg("url.dll,FileProtocolHandler");
        command
    } else {
        Command::new("xdg-open")
    };
    let _ = command.arg(page).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
}

/// Waits for the browser to bring a code.
async fn wait(listener: &TcpListener) -> Result<String> {
    loop {
        let Ok((stream, _)) = listener.accept().await else { continue };
        // Browsers also open connections that they do not use.
        if let Ok(Some(brought)) = timeout(Duration::from_secs(5), hear(stream)).await {
            return brought.map_err(|reason| Error::Setup(format!("you are not signed in: {reason}")));
        }
    }
}

async fn hear(mut stream: TcpStream) -> Option<std::result::Result<String, String>> {
    let mut line = String::new();
    BufReader::new((&mut stream).take(8 * 1024)).read_line(&mut line).await.ok()?;
    let path = line.strip_prefix("GET ")?.split(' ').next()?;
    let url = Url::parse("http://127.0.0.1").ok()?.join(path).ok()?;
    let brought = url.query_pairs().find_map(|(name, value)| match &*name {
        "code" => Some(Ok(value.into_owned())),
        "error" => Some(Err(value.into_owned())),
        _ => None,
    });
    let (status, text) = match brought {
        Some(Ok(_)) => ("200 OK", "You can close this page and go back to your terminal."),
        Some(Err(_)) => ("200 OK", "You are not signed in. Your terminal says why."),
        None => ("404 Not Found", ""),
    };
    let length = text.len();
    let head = "Content-Type: text/plain; charset=utf-8\r\nReferrer-Policy: no-referrer\r\nConnection: close";
    let answer = format!("HTTP/1.1 {status}\r\n{head}\r\nContent-Length: {length}\r\n\r\n{text}");
    let _ = stream.write_all(answer.as_bytes()).await;
    let _ = stream.shutdown().await;
    brought
}

pub fn file() -> Result<PathBuf> {
    let settings = settings().ok_or_else(|| Error::Setup("there is no home directory to keep your sign-in in".into()))?;
    Ok(settings.join("servers.json"))
}

pub fn read(file: &Path) -> Result<Known> {
    let text = match fs::read(file) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Known::default()),
        Err(source) => return Err(Error::Io { context: format!("cannot read {}", file.display()), source }),
    };
    serde_json::from_slice(&text).map_err(|error| Error::Setup(format!("{}: {error}", file.display())))
}

/// Writes a file that only this user can read, and never half of it.
pub fn write(file: &Path, known: &impl Serialize) -> Result<()> {
    let draft = file.with_extension(std::process::id().to_string());
    let written = file.parent().map_or(Ok(()), fs::create_dir_all).and_then(|()| {
        let mut options = fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        options.open(&draft)?.write_all(&serde_json::to_vec_pretty(known)?)?;
        fs::rename(&draft, file)
    });
    written.map_err(|source| Error::Io { context: format!("cannot write {}", file.display()), source })
}
