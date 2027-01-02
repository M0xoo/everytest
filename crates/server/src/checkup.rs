//! `everytest server check`: whether everything that a server needs works, one line each.

use std::{
    net::{Ipv4Addr, Ipv6Addr, SocketAddr},
    time::Duration,
};

use everytest_engine::{Error, Result};
use everytest_protocol::{
    ErrorCode, PluginError, alert, chat,
    ci::{self, READY},
    news,
    sign_in::{self, BEGIN, Begin, FINISH, Finish, Page, Person},
};
use reqwest::{Response, tls::TlsInfo};
use serde::de::IgnoredAny;
use tokio::net::TcpListener;
use url::Url;
use x509_cert::der::Decode;

use crate::{
    accounts::{Accounts, now},
    api::{ABOUT, About, HERE, SIGNED_IN},
    backup,
    config::{self, Chosen, Config, is_here},
    http::Refused,
    machines::Machines,
    secret::{hash, random},
    setup::{named, start},
    store::{self, Opened, Store},
};

const PATIENCE: Duration = Duration::from_secs(10);
/// Where a check leaves what shows that two servers have the same storage.
const MARK: &str = "check/";
const DAY: u64 = 24 * 60 * 60;
/// Proxies that get certificates by themselves do it about 30 days before the end.
const SOON: u64 = 14;

type Found = std::result::Result<String, String>;

/// Prints what works and what does not, and answers whether all of it does.
pub async fn check(config: &std::path::Path) -> Result<bool> {
    let config = &named(config);
    #[cfg(unix)]
    if let Some(is_well) = crate::service::checked(config).await {
        return Ok(is_well);
    }
    let read = config::read(config)?;
    let file = config.display();
    let address = read.reached_at(read.listen)?;
    let Config { listen, directory, storage, files, sign_in, ci, connections, chats, alerts, machines, .. } = read;
    let mut is_well = true;
    let mut say = |what: &str, found: Found| {
        is_well &= found.is_ok();
        let (sign, text) = match &found {
            Ok(text) => ("✓", text),
            Err(text) => ("✗", text),
        };
        println!("  {sign} {what}: {text}");
    };

    let runs = match TcpListener::bind(listen).await {
        Ok(_) => {
            Err(format!("nothing listens on {listen}. Start it: {}. If it does not stay on, its log says why", start(&directory)))
        }
        Err(error) if error.kind() == std::io::ErrorKind::AddrInUse => answers(listen)
            .await
            .then(|| format!("listens on {listen}"))
            .ok_or_else(|| format!("another program uses {listen}. End it, or name another port as `listen` in {file}")),
        Err(error) => Err(format!("cannot listen on {listen}: {error}")),
    };
    let store = Store::open(storage, files, &directory).await;
    let (mut reached, certificate) = reach(&address).await;
    if reached.is_ok() && is_another(store.as_ref().ok(), listen, &address).await {
        reached = Err(format!("{address} leads to another server of EveryTest, not to this one"));
    }
    // A server that does not run, or a certificate that is not good, says nothing about the name.
    if runs.is_ok() && !certificate.as_ref().is_some_and(Found::is_err) {
        reached = reached.map_err(|problem| {
            format!(
                "{problem}. If the address is wrong, correct `address` in {file}. If it is right, look at the proxy and your DNS"
            )
        });
    }
    if is_here(&address) {
        reached = reached.map(|found| {
            format!(
                "{found}, but only on this computer. For others, set `address` in {file} to the https:// address of your proxy"
            )
        });
    }
    say("server", runs);
    say("address", reached);
    if let Some(certificate) = certificate {
        say("certificate", certificate);
    }
    let store = match store {
        Ok(store) => {
            let known = backup::is_known(&store).await.and_then(|()| crate::setup::has_room(&directory));
            say("storage", known.map(|()| "can be read, and its disk has room".into()).map_err(|error| error.to_string()));
            Some(store)
        }
        Err(error) => {
            say("storage", Err(error.to_string()));
            None
        }
    };
    if sign_in.is_empty() {
        say("sign-in", Ok("only the owner, by the link of `everytest server link`".into()));
    }
    for (name, chosen) in sign_in {
        let found = enter(&name, chosen, &directory, &address).await;
        say(&format!("sign-in with {name}"), found.map_err(|problem| format!("{problem}. It is `{name}` in {file}")));
    }
    for (name, chosen) in ci {
        let found = proves(chosen, &directory).await;
        say(&format!("ci with {name}"), found.map_err(|problem| format!("{problem}. It is `{name}` below `ci` in {file}")));
    }
    for (name, (of, chosen)) in connections {
        let found = Opened::open(chosen, news::KIND, &directory).await;
        let found = found.map(|_| format!("the plugin starts, and tells the pull requests that jobs of {of} test"));
        say(
            &format!("connection {name}"),
            found.map_err(|error| format!("{error}. It is `{name}` below `connections` in {file}")),
        );
    }
    for (name, chosen) in chats {
        let found = Opened::open(chosen, chat::KIND, &directory).await;
        let found = found.map(|_| "the plugin starts, and webhooks can be for it".to_owned());
        say(&format!("chat {name}"), found.map_err(|error| format!("{error}. It is `{name}` below `chats` in {file}")));
    }
    for (name, (watched, chosen)) in alerts {
        let found = Opened::open(chosen, alert::KIND, &directory).await;
        let found =
            found.map(|_| format!("the plugin starts, and hears of {} on {}", watched.projects.join(", "), watched.branch));
        say(&format!("alert {name}"), found.map_err(|error| format!("{error}. It is `{name}` below `alerts` in {file}")));
    }
    match (machines, store) {
        (None, _) => say("machines", Ok("none, so tests run where they are started".into())),
        (Some(machines), Some(store)) => {
            let machines = Machines::open(machines, &directory, &store).await;
            let machines = machines.map_err(|error| error.to_string()).and_then(|machines| match &machines.offer.problems[..] {
                [] if is_here(&address) => Err(format!(
                    "the plugin has some to give, but other computers and containers do not reach the server at {address}, so they \
                     cannot tell it how a run goes. Set `address` in {file} to one that they reach"
                )),
                [] => Ok("the plugin has some to give".into()),
                problems => Err(problems.join("\n    ")),
            });
            say("machines", machines);
        }
        (Some(_), None) => say("machines", Err("not tried, as the storage does not work".into())),
    }
    Ok(is_well)
}

/// Whether a server of EveryTest is there.
pub async fn answers(listen: SocketAddr) -> bool {
    let Some(address) = local(listen) else { return false };
    reach(&address).await.0.is_ok()
}

fn local(mut listen: SocketAddr) -> Option<Url> {
    if listen.ip().is_unspecified() {
        listen.set_ip(if listen.is_ipv4() { Ipv4Addr::LOCALHOST.into() } else { Ipv6Addr::LOCALHOST.into() });
    }
    Url::parse(&format!("http://{listen}")).ok()
}

/// Whether the server at `address` has another storage than the one that listens here. If that one cannot tell, nobody knows.
async fn is_another(store: Option<&Store>, listen: SocketAddr, address: &Url) -> bool {
    let (Some(store), Some(here), Ok(mark)) = (store, local(listen), random()) else { return false };
    let left = store::new(format!("{MARK}{}", hash(&mark)), &true, Some(now() + 60));
    if !store.write(vec![left]).await.unwrap_or(false) {
        return false;
    }
    let path = format!("{HERE}/{mark}");
    let knows = async |address: &Url| get(address, &path, false).await.is_ok_and(|answer| answer.status().is_success());
    knows(&here).await && !knows(address).await
}

impl Accounts {
    pub async fn has_mark(&self, mark: &str) -> std::result::Result<bool, Refused> {
        Ok(self.store.read::<bool>(format!("{MARK}{}", hash(mark))).await?.is_some())
    }
}

/// Whether others get to something that is not this server. A proxy whose server is off is not.
pub async fn is_elsewhere(store: &Store, listen: SocketAddr, address: &Url) -> bool {
    let Ok(answer) = ask(address, false).await else { return false };
    if answer.status().is_server_error() {
        return false;
    }
    answer.json::<About>().await.is_err() || is_another(Some(store), listen, address).await
}

/// `is_looking` only wants to see the certificate, also one that is not good.
async fn ask(address: &Url, is_looking: bool) -> reqwest::Result<Response> {
    get(address, ABOUT, is_looking).await
}

async fn get(address: &Url, path: &str, is_looking: bool) -> reqwest::Result<Response> {
    let client = config::client(address).timeout(PATIENCE).tls_info(true);
    let client = client.tls_danger_accept_invalid_certs(is_looking).build()?;
    client.get(format!("{}{path}", address.as_str().trim_end_matches('/'))).send().await
}

fn certificate(answer: &Response) -> Option<Found> {
    answer.extensions().get::<TlsInfo>().and_then(TlsInfo::peer_certificate).map(ends)
}

/// Goes to the address as others do.
async fn reach(address: &Url) -> (Found, Option<Found>) {
    let answer = match ask(address, false).await {
        Ok(answer) => answer,
        Err(error) => {
            let reason = reason(&error);
            let shown = ask(address, true).await.ok().and_then(|answer| certificate(&answer));
            // One that has not ended can still be of another name, or of somebody whom nobody knows.
            let shown = shown.map(|found| found.and_then(|_| Err(format!("is not good: {reason}"))));
            return match shown {
                Some(_) => (Err(format!("cannot reach {address} from here, because of its certificate")), shown),
                None => {
                    // What proxies say for a name that they do not know.
                    let is_unknown = reason.contains("fatal alert");
                    let more =
                        ": the proxy has no certificate for this name. With Docker, `ADDRESS` in .env has to have the same one";
                    (Err(format!("cannot reach {address} from here: {reason}{}", if is_unknown { more } else { "" })), None)
                }
            };
        }
    };
    let certificate = certificate(&answer);
    let status = answer.status();
    let reached = match answer.json::<About>().await {
        Ok(_) => Ok(format!("{address} leads to this server")),
        Err(_) if status.is_server_error() => {
            Err(format!("{address} answers {status}: what is in front of the server does not reach it"))
        }
        Err(_) => Err(format!("{address} leads to something else, which answers {status}")),
    };
    (reached, certificate)
}

/// What it began with, which says more than that something failed.
pub fn reason(error: &dyn std::error::Error) -> String {
    let mut reason = error;
    while let Some(source) = reason.source() {
        reason = source;
    }
    let reason = reason.to_string();
    if reason.contains("UnknownIssuer") {
        return "this computer does not know the authority that made its certificate. Add that to those it trusts".into();
    }
    // What follows is in seconds since 1970.
    reason.split(": verification time").next().unwrap_or_default().to_owned()
}

fn ends(certificate: &[u8]) -> Found {
    let certificate = x509_cert::Certificate::from_der(certificate).map_err(|error| format!("cannot be read: {error}"))?;
    let end = certificate.tbs_certificate().validity().not_after.to_unix_duration().as_secs();
    let left = end.saturating_sub(now()) / DAY;
    let renew = "If the proxy in front gets it by itself, look at its log, and whether ports 80 and 443 lead to it. If it is \
                 your own, put a new one there and start the proxy again";
    if end < now() {
        Err(format!("ended {} days ago. {renew}", (now() - end) / DAY))
    } else if left < SOON {
        Err(format!("ends in {left} days. {renew}"))
    } else {
        Ok(format!("good for {left} days"))
    }
}

/// Whether a sign-in fails for everybody, such as by a wrong secret, and not for this person.
pub fn is_of_server(error: &PluginError) -> bool {
    error.code != ErrorCode::Invalid || error.message.to_lowercase().contains("client")
}

/// What whoever runs the server can do about it.
pub fn wrong_client(error: &PluginError) -> String {
    if error.message.to_lowercase().contains("client") {
        format!("the client or its secret is wrong ({}). Compare both with what the service shows", error.message)
    } else {
        error.message.clone()
    }
}

/// Goes as far as anybody gets without a person.
/// Whether the tokens of a CI service can be checked.
async fn proves(chosen: Chosen, directory: &std::path::Path) -> Found {
    let plugin = Opened::open(chosen, ci::KIND, directory).await.map_err(|error| error.to_string())?;
    match plugin.ask::<IgnoredAny>(READY, &()).await {
        Ok(_) => Ok("the service answers, so its jobs need no key".into()),
        Err(error) if error.code == ErrorCode::Unsupported => Ok("the plugin starts".into()),
        Err(error) => Err(error.message),
    }
}

async fn enter(name: &str, chosen: Chosen, directory: &std::path::Path, address: &Url) -> Found {
    let told = |error: Error| error.to_string();
    let plugin = Opened::open(chosen, sign_in::KIND, directory).await.map_err(told)?;
    let back = format!("{}{SIGNED_IN}{name}", address.as_str().trim_end_matches('/'));
    let begin = Begin { back: back.clone(), state: "check".into() };
    let page: Page = plugin.ask(BEGIN, &begin).await.map_err(|error: PluginError| error.message)?;
    // The service refuses this code. If it refuses the client before that, nobody can sign in.
    let query = [("code", "check"), ("state", "check")].map(|(name, value)| (name.to_owned(), value.to_owned()));
    let finish = Finish { back: back.clone(), kept: page.kept, query: query.into() };
    match plugin.ask::<Person>(FINISH, &finish).await {
        Err(error) if is_of_server(&error) => Err(wrong_client(&error)),
        _ => Ok(format!("the service answers. It has to know the address {back}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_authority_that_nobody_knows_is_said_in_plain_words() {
        let error = std::io::Error::other("invalid peer certificate: UnknownIssuer");
        let said = reason(&error);
        assert!(said.contains("does not know the authority") && said.contains("certificate"), "{said}");
    }
}
