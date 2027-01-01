//! How whoever runs the server signs in without a service that knows them: by a link that works once.
//!
//! The link is written to the storage, by a command on the computer of the server, so nobody makes one from outside. All links sign
//! in the same person. Opening one uses nothing up, as chats and mail programs also open what they show: the page has a button.

use everytest_protocol::{PluginError, sign_in::Person, storage::Change};
use serde::{Deserialize, Serialize};
use url::Url;

use crate::{
    accounts::{self, Accounts, now},
    api::{OWNER, Token},
    http::Refused,
    secret::{hash, random},
    store::{Found, Store, removed},
};

/// In minutes.
pub const GOOD_FOR: u64 = 15;
/// There is one at a time, so a new link ends the one before.
const KEY: &str = "owner/link";
/// Where a way to sign in has its name. No way in `server.yml` can be called that.
const WAY: &str = "@link";
const ID: &str = "owner";

#[derive(Serialize, Deserialize)]
struct Link {
    hash: String,
    /// Of whoever runs the server.
    name: String,
}

pub const PAGE: &str = "<!doctype html>
<html lang=en>
<meta charset=utf-8>
<meta name=viewport content='width=device-width'>
<title>Sign in - EveryTest</title>
<style>:root { color-scheme: light dark; font: 16px/1.5 system-ui } body { max-width: 26rem; margin: 20vh auto; padding: 0 1rem }
button { font: inherit; padding: .5rem 1rem }</style>
<h1>Sign in as the owner</h1>
<p>This signs in whoever runs this server, in this browser. The link works once.
<form method=post><button>Sign in</button></form>
</html>
";

/// What whoever runs this server is called, if they were here before.
pub async fn name(store: &Store) -> Result<Option<String>, PluginError> {
    if let Some(name) = accounts::name_of(store, WAY, ID).await? {
        return Ok(Some(name));
    }
    // They have a link, and did not use it yet.
    Ok(store.read::<Link>(KEY.into()).await?.map(|found| found.value.name))
}

/// Makes the link, for the server that others reach at `address`.
pub async fn make(store: &Store, address: &Url, name: String) -> Result<String, PluginError> {
    let secret = random().map_err(PluginError::internal)?;
    let link = Link { hash: hash(&secret), name };
    loop {
        let version = store.read::<Link>(KEY.into()).await?.map(|found| found.version);
        let expires = Some(now() + GOOD_FOR * 60);
        if store.write(vec![Change { key: KEY.into(), version, value: Some(serde_json::json!(link)), expires }]).await? {
            return Ok(format!("{}{OWNER}/{secret}", address.as_str().trim_end_matches('/')));
        }
    }
}

fn over() -> Refused {
    Refused::not_found(
        "this link is over, was used, or there is a newer one. `everytest server link` on the server makes another",
    )
}

impl Accounts {
    async fn link(&self, secret: &str) -> Result<Found<Link>, Refused> {
        let link = self.store.read::<Link>(KEY.into()).await?;
        link.filter(|link| link.value.hash == hash(secret)).ok_or_else(over)
    }

    /// Says no if a link is not good any more.
    pub async fn is_link(&self, secret: &str) -> Result<(), Refused> {
        self.link(secret).await.map(|_| ())
    }

    /// Uses the link up, and answers the person whom it signs in.
    async fn follow_link(&self, secret: &str) -> Result<(String, String), Refused> {
        let Found { value: Link { name, .. }, version } = self.link(secret).await?;
        if !self.store.write(vec![removed(KEY.into(), version)]).await? {
            return Err(over());
        }
        // Whoever runs the server is no stranger who gets less.
        let person = self.person(WAY, Person { id: ID.into(), name: name.clone(), since: Some(0) }).await?;
        Ok((person, name))
    }

    /// Signs in the command.
    pub async fn command_by_link(&self, secret: &str) -> Result<Token, Refused> {
        let (person, name) = self.follow_link(secret).await?;
        Ok(Token { token: self.command_token(person).await?, name })
    }

    /// Signs in a browser, and answers its cookie.
    pub async fn browser_by_link(&self, secret: &str) -> Result<String, Refused> {
        let (person, _) = self.follow_link(secret).await?;
        self.session(person).await
    }
}
