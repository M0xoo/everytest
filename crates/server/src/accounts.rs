//! Who somebody is: signing in, and the tokens that prove it afterwards.
//!
//! A browser goes from the command to this server, to the service that knows the person, back here, and to the port on which
//! the command listens. What it carries at the end is worth nothing without the secret that never left the command, so a link
//! that somebody else made signs nobody in for them.

use std::{
    collections::BTreeMap,
    time::{SystemTime, UNIX_EPOCH},
};

use everytest_protocol::{
    ErrorCode, PluginError,
    sign_in::{BEGIN, Begin, FINISH, Finish, Page, Person},
};
use serde::{Deserialize, Serialize};
use url::Url;

use crate::{
    api::{Claim, Leaving, Me, SIGNED_IN, Token},
    http::Refused,
    secret::{hash, random},
    store::{Found, Opened, Store, new, removed},
};

/// How long somebody may take to sign in, in seconds.
const SIGNING_IN: u64 = 10 * 60;
/// How long the command may take to fetch its token once the browser is back.
const CLAIMING: u64 = 2 * 60;
const SIGNED_IN_FOR: u64 = 90 * 24 * 60 * 60;
/// What a token begins with, so that people and scanners recognise one that got lost.
const TOKEN: &str = "everytest_login_";

pub struct Accounts {
    pub store: Store,
    pub ways: BTreeMap<String, Opened>,
    /// How others reach this server.
    pub address: Url,
}

/// A browser that is at the service now.
#[derive(Serialize, Deserialize)]
struct Pending {
    way: String,
    kept: String,
    leaving: Leaving,
}

/// Somebody who is back, but whose command has not asked for its token yet.
#[derive(Serialize, Deserialize)]
struct Grant {
    person: String,
    challenge: String,
}

#[derive(Serialize, Deserialize)]
struct Account {
    name: String,
    since: u64,
}

#[derive(Serialize, Deserialize)]
struct Login {
    person: String,
}

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}

fn unknown_way(way: &str) -> Refused {
    Refused::not_found(format!("this server has no way to sign in called {way}"))
}

impl Accounts {
    fn back(&self, way: &str) -> String {
        format!("{}{SIGNED_IN}{way}", self.address.as_str().trim_end_matches('/'))
    }

    /// Where the browser goes to sign in.
    pub async fn leave(&self, way: &str, leaving: Leaving) -> Result<String, Refused> {
        let plugin = self.ways.get(way).ok_or_else(|| unknown_way(way))?;
        let state = random()?;
        let page: Page = plugin.ask(BEGIN, &Begin { back: self.back(way), state: state.clone() }).await?;
        let pending = Pending { way: way.to_owned(), kept: page.kept, leaving };
        self.store.write(vec![new(format!("pending/{}", hash(&state)), &pending, Some(now() + SIGNING_IN))]).await?;
        Ok(page.url)
    }

    /// Where the browser goes when the service sent it back: to the command.
    pub async fn come_back(&self, way: &str, query: BTreeMap<String, String>) -> Result<String, Refused> {
        let plugin = self.ways.get(way).ok_or_else(|| unknown_way(way))?;
        let late = || Refused::invalid("this took too long, or was done before. Run `everytest login` again");
        let key = format!("pending/{}", hash(query.get("state").map_or("", String::as_str)));
        let Found { value: pending, version } = self.store.read::<Pending>(key.clone()).await?.ok_or_else(late)?;
        if pending.way != way || !self.store.write(vec![removed(key, version)]).await? {
            return Err(late());
        }
        let finish = Finish { back: self.back(way), kept: pending.kept, query };
        let mut command = Url::parse(&format!("http://127.0.0.1:{}/", pending.leaving.port)).map_err(PluginError::internal)?;
        match plugin.ask::<Person>(FINISH, &finish).await {
            Ok(person) => {
                let person = self.person(way, person).await?;
                let code = random()?;
                let grant = Grant { person, challenge: pending.leaving.challenge };
                self.store.write(vec![new(format!("grant/{}", hash(&code)), &grant, Some(now() + CLAIMING))]).await?;
                command.query_pairs_mut().append_pair("code", &code);
            }
            Err(error) if error.code == ErrorCode::Invalid => {
                command.query_pairs_mut().append_pair("error", &error.message);
            }
            Err(error) => return Err(error.into()),
        }
        Ok(command.into())
    }

    /// The account of somebody whom the service knows, made when they come for the first time.
    async fn person(&self, way: &str, person: Person) -> Result<String, Refused> {
        let key = format!("login/{way}/{}", person.id);
        loop {
            if let Some(login) = self.store.read::<Login>(key.clone()).await? {
                return Ok(login.value.person);
            }
            let id = random()?;
            let account = Account { name: person.name.clone(), since: now() };
            let login = Login { person: id.clone() };
            // It fails if the same person signs in twice at the same moment, and then the other one has made it.
            if self.store.write(vec![new(key.clone(), &login, None), new(format!("person/{id}"), &account, None)]).await? {
                return Ok(id);
            }
        }
    }

    pub async fn claim(&self, claim: &Claim) -> Result<Token, Refused> {
        let refused = || Refused::unauthorized("this sign-in is over. Run `everytest login` again");
        let key = format!("grant/{}", hash(&claim.code));
        let Found { value: grant, version } = self.store.read::<Grant>(key.clone()).await?.ok_or_else(refused)?;
        if hash(&claim.secret) != grant.challenge {
            return Err(refused());
        }
        let account = self.store.read::<Account>(format!("person/{}", grant.person)).await?.ok_or_else(refused)?;
        let token = format!("{TOKEN}{}", random()?);
        let login = Login { person: grant.person };
        let kept = new(format!("token/{}", hash(&token)), &login, Some(now() + SIGNED_IN_FOR));
        if !self.store.write(vec![removed(key, version), kept]).await? {
            return Err(refused());
        }
        Ok(Token { token, name: account.value.name })
    }

    /// Whose token it is.
    pub async fn who(&self, token: &str) -> Result<Me, Refused> {
        let refused = || Refused::unauthorized("you are not signed in here. Run `everytest login`");
        let login = self.store.read::<Login>(format!("token/{}", hash(token))).await?.ok_or_else(refused)?;
        let account = self.store.read::<Account>(format!("person/{}", login.value.person)).await?.ok_or_else(refused)?;
        Ok(Me { id: login.value.person, name: account.value.name })
    }

    /// Ends a token. One that is not there has ended already.
    pub async fn end(&self, token: &str) -> Result<(), Refused> {
        let key = format!("token/{}", hash(token));
        if let Some(login) = self.store.read::<Login>(key.clone()).await? {
            self.store.write(vec![removed(key, login.version)]).await?;
        }
        Ok(())
    }
}
