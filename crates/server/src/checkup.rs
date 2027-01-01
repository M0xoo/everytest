//! `everytest server check`: whether everything that a server needs works, one line each.

use std::{
    net::{Ipv4Addr, Ipv6Addr, SocketAddr},
    time::Duration,
};

use everytest_engine::{Error, Result};
use everytest_protocol::{
    ErrorCode, PluginError,
    sign_in::{self, BEGIN, Begin, FINISH, Finish, Page, Person},
};
use reqwest::{Client, Response, tls::TlsInfo};
use tokio::net::TcpListener;
use url::Url;
use x509_cert::der::Decode;

use crate::{
    accounts::now,
    api::{ABOUT, About, SIGNED_IN},
    backup,
    config::{self, Chosen, Config},
    machines::Machines,
    setup::named,
    store::{Opened, Store},
};

const PATIENCE: Duration = Duration::from_secs(10);
const DAY: u64 = 24 * 60 * 60;
/// Proxies that get certificates by themselves do it about 30 days before the end.
const SOON: u64 = 14;

type Found = std::result::Result<String, String>;

/// Prints what works and what does not, and answers whether all of it does.
pub async fn check(config: &std::path::Path) -> Result<bool> {
    let config = &named(config);
    let read = config::read(config)?;
    let file = config.display();
    let address = read.reached_at(read.listen)?;
    let Config { listen, directory, storage, files, sign_in, machines, .. } = read;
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
        Ok(_) => Err(format!("nothing listens on {listen}. Start it: everytest server")),
        Err(error) if error.kind() == std::io::ErrorKind::AddrInUse => answers(listen)
            .await
            .then(|| format!("listens on {listen}"))
            .ok_or_else(|| format!("another program uses {listen}. End it, or name another port as `listen` in {file}")),
        Err(error) => Err(format!("cannot listen on {listen}: {error}")),
    };
    say("server", runs);
    let (reached, certificate) = reach(&address).await;
    say("address", reached.map_err(|problem| format!("{problem}. If the name is wrong, correct `address` in {file}")));
    if let Some(certificate) = certificate {
        say("certificate", certificate);
    }
    let store = match Store::open(storage, files, &directory).await {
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
        say(&format!("sign-in with {name}"), found.map_err(|problem| format!("{problem}. Look at `{name}` in {file}")));
    }
    match (machines, store) {
        (None, _) => say("machines", Ok("none, so tests run where they are started".into())),
        (Some(machines), Some(store)) => {
            let machines = Machines::open(machines, &directory, &store).await;
            say("machines", machines.map(|_| "the plugin has some to give".into()).map_err(|error| error.to_string()));
        }
        (Some(_), None) => say("machines", Err("not tried, as the storage does not work".into())),
    }
    Ok(is_well)
}

/// Whether a server of EveryTest is there.
async fn answers(mut listen: SocketAddr) -> bool {
    if listen.ip().is_unspecified() {
        listen.set_ip(if listen.is_ipv4() { Ipv4Addr::LOCALHOST.into() } else { Ipv6Addr::LOCALHOST.into() });
    }
    let Ok(address) = Url::parse(&format!("http://{listen}")) else { return false };
    reach(&address).await.0.is_ok()
}

/// Whether others get to something that is no server of EveryTest. A proxy whose server is off is not.
pub async fn is_elsewhere(address: &Url) -> bool {
    let Ok(answer) = ask(address, false).await else { return false };
    !answer.status().is_server_error() && answer.json::<About>().await.is_err()
}

/// `is_looking` only wants to see the certificate, also one that is not good.
async fn ask(address: &Url, is_looking: bool) -> reqwest::Result<Response> {
    let client = Client::builder().timeout(PATIENCE).redirect(reqwest::redirect::Policy::none()).tls_info(true);
    let client = client.tls_danger_accept_invalid_certs(is_looking).build()?;
    client.get(format!("{}{ABOUT}", address.as_str().trim_end_matches('/'))).send().await
}

fn certificate(answer: &Response) -> Option<Found> {
    answer.extensions().get::<TlsInfo>().and_then(TlsInfo::peer_certificate).map(ends)
}

/// Goes to the address as others do.
async fn reach(address: &Url) -> (Found, Option<Found>) {
    let answer = match ask(address, false).await {
        Ok(answer) => answer,
        Err(error) => {
            let shown = ask(address, true).await.ok().and_then(|answer| certificate(&answer));
            return (Err(format!("cannot reach {address} from here: {}", reason(&error))), shown);
        }
    };
    let certificate = certificate(&answer);
    let status = answer.status();
    let reached = match answer.json::<About>().await {
        Ok(_) => Ok(format!("{address} leads to a server of EveryTest")),
        Err(_) => Err(format!("{address} leads to something else, which answers {status}. Look at the proxy and your DNS")),
    };
    (reached, certificate)
}

/// What it began with, which says more than that something failed.
pub fn reason(error: &dyn std::error::Error) -> String {
    let mut reason = error;
    while let Some(source) = reason.source() {
        reason = source;
    }
    reason.to_string()
}

fn ends(certificate: &[u8]) -> Found {
    let certificate = x509_cert::Certificate::from_der(certificate).map_err(|error| format!("cannot be read: {error}"))?;
    let end = certificate.tbs_certificate.validity.not_after.to_unix_duration().as_secs();
    let left = end.saturating_sub(now()) / DAY;
    let renew = "The proxy in front renews it: look at its log, and whether ports 80 and 443 lead to it";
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

/// Goes as far as anybody gets without a person.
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
        Err(error) if is_of_server(&error) => Err(error.message),
        _ => Ok(format!("the service answers. It has to know the address {back}")),
    }
}
