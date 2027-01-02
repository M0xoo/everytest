//! Who somebody is: signing in, and the tokens that prove it afterwards.
//!
//! A browser goes from the command to this server, to the service that knows the person, back here, and to the port on which
//! the command listens. What it carries at the end is worth nothing without the secret that never left the command, so a link
//! that somebody else made signs nobody in for them.
//!
//! A browser that stays on the pages of this server gets a cookie when it leaves, and has to have it when it is back. So nobody can
//! send it a link that signs it in as somebody else.

use std::{
    collections::BTreeMap,
    time::{SystemTime, UNIX_EPOCH},
};

use everytest_protocol::{
    ErrorCode, PluginError,
    sign_in::{BEGIN, Begin, FINISH, Finish, Page, Person},
    storage::Change,
};
use serde::{Deserialize, Serialize};
use url::Url;

use crate::{
    api::{Claim, Leaving, SIGNED_IN, Token, Way},
    checkup,
    config::{Clock, Watched},
    http::{Refused, log},
    limits::Limits,
    machines::Machines,
    news::News,
    secret::{hash, random},
    store::{Found, Opened, Store, changed, new, removed},
};

/// How long somebody may take to sign in, in seconds.
const SIGNING_IN: u64 = 10 * 60;
/// How long the command may take to fetch its token once the browser is back.
const CLAIMING: u64 = 2 * 60;
const SIGNED_IN_FOR: u64 = 90 * 24 * 60 * 60;
/// What a token begins with, so that people and scanners recognise one that got lost.
const TOKEN: &str = "everytest_login_";
const SESSION_TOKEN: &str = "everytest_session_";

/// The cookie of a browser that is signed in.
pub const SESSION: &str = "session";
/// The cookie of a browser that is at the service now.
pub const LEFT: &str = "signing-in";

pub struct Accounts {
    pub store: Store,
    pub ways: BTreeMap<String, (Way, Opened)>,
    /// The services that prove which repository a job belongs to.
    pub ci: BTreeMap<String, Opened>,
    /// What tells pull requests of their runs, each with the one of `ci` whose jobs it is for.
    pub connections: BTreeMap<String, (String, Opened)>,
    /// What writes to channels of chats.
    pub chats: BTreeMap<String, Opened>,
    /// What keeps something open as long as a branch fails, each with what it watches.
    pub alerts: BTreeMap<String, (Watched, Opened)>,
    /// How others reach this server.
    pub address: Url,
    /// What `--on` calls it.
    pub on: String,
    /// For how many days.
    pub keep_runs: u32,
    pub limits: Limits,
    pub machines: Option<Machines>,
    pub news: News,
    pub clock: Clock,
}

/// A browser that is at the service now.
#[derive(Serialize, Deserialize)]
struct Pending {
    way: String,
    kept: String,
    then: Then,
}

/// Where a browser goes once it is signed in.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Then {
    /// To the command that waits for it.
    Command(Leaving),
    /// To a page of this server, if it has the cookie that this is the hash of.
    Page { url: String, left: String },
}

/// Where a browser goes now, and the cookie that it takes along.
pub struct Going {
    pub url: String,
    pub cookie: Option<String>,
}

/// Somebody who is back, but whose command has not asked for its token yet.
#[derive(Serialize, Deserialize)]
struct Grant {
    person: String,
    challenge: String,
}

/// Somebody who signed in at least once.
#[derive(Serialize, Deserialize)]
pub struct Somebody {
    pub name: String,
    pub since: u64,
    /// The team they made.
    pub made: Option<String>,
    pub ways: Vec<Connected>,
}

/// A way to sign in that somebody used.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Connected {
    pub way: String,
    /// What they are called there.
    pub name: String,
    /// When they came there, in seconds since 1970.
    pub since: Option<u64>,
}

#[derive(Serialize, Deserialize)]
struct Login {
    person: String,
}

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}

/// What somebody is called who signed in this way before.
pub async fn name_of(store: &Store, way: &str, id: &str) -> Result<Option<String>, PluginError> {
    let Some(login) = store.read::<Login>(format!("login/{way}/{id}")).await? else { return Ok(None) };
    let somebody = store.read::<Somebody>(format!("person/{}", login.value.person)).await?;
    Ok(somebody.map(|found| found.value.name))
}

/// What is kept of a token.
fn signed_in(token: &str, person: String) -> Change {
    new(format!("token/{}", hash(token)), &Login { person }, Some(now() + SIGNED_IN_FOR))
}

fn unknown_way(way: &str) -> Refused {
    Refused::not_found(format!("this server has no way to sign in called {way}"))
}

impl Accounts {
    fn back(&self, way: &str) -> String {
        format!("{}{SIGNED_IN}{way}", self.address.as_str().trim_end_matches('/'))
    }

    /// What a cookie is called here. With `__Host-` browsers take it from this server only, and not from another one of its domain.
    pub fn cookie_name(&self, name: &str) -> String {
        if self.address.scheme() == "https" { format!("__Host-{name}") } else { name.to_owned() }
    }

    /// A cookie that only this server gets, and no script in a page.
    pub fn cookie(&self, name: &str, value: &str, seconds: u64) -> String {
        let secure = if self.address.scheme() == "https" { "; Secure" } else { "" };
        format!("{}={value}; Path=/; Max-Age={seconds}; HttpOnly; SameSite=Lax{secure}", self.cookie_name(name))
    }

    /// Where the browser goes to sign in for the command.
    pub async fn leave_for_command(&self, way: &str, leaving: Leaving) -> Result<Going, Refused> {
        Ok(Going { url: self.leave(way, Then::Command(leaving)).await?, cookie: None })
    }

    /// Where the browser goes to sign in for the pages of this server, one of which is `page`.
    pub async fn leave_for_page(&self, way: &str, page: &str) -> Result<Going, Refused> {
        let left = random()?;
        let then = Then::Page { url: self.page(page).into(), left: hash(&left) };
        let url = self.leave(way, then).await?;
        Ok(Going { url, cookie: Some(self.cookie(LEFT, &left, SIGNING_IN)) })
    }

    /// The page at a path of this server. Whatever would leave it becomes the first page.
    pub fn page(&self, path: &str) -> Url {
        let page = self.address.join(path).ok().filter(|page| path.starts_with('/') && page.origin() == self.address.origin());
        page.unwrap_or_else(|| self.address.clone())
    }

    async fn leave(&self, way: &str, then: Then) -> Result<String, Refused> {
        let (_, plugin) = self.ways.get(way).ok_or_else(|| unknown_way(way))?;
        let state = random()?;
        let page: Page = plugin.ask(BEGIN, &Begin { back: self.back(way), state: state.clone() }).await?;
        let pending = Pending { way: way.to_owned(), kept: page.kept, then };
        self.store.write(vec![new(format!("pending/{}", hash(&state)), &pending, Some(now() + SIGNING_IN))]).await?;
        Ok(page.url)
    }

    /// Where the browser goes when the service sent it back. `left` is the cookie it got when it left.
    pub async fn come_back(&self, way: &str, query: BTreeMap<String, String>, left: Option<&str>) -> Result<Going, Refused> {
        let (_, plugin) = self.ways.get(way).ok_or_else(|| unknown_way(way))?;
        let late = || Refused::invalid("this took too long, was done before, or began in another browser. Sign in again");
        let key = format!("pending/{}", hash(query.get("state").map_or("", String::as_str)));
        let Found { value: pending, version } = self.store.read::<Pending>(key.clone()).await?.ok_or_else(late)?;
        let is_same = match &pending.then {
            Then::Command(_) => true,
            Then::Page { left: hashed, .. } => left.is_some_and(|left| hash(left) == *hashed),
        };
        if pending.way != way || !is_same || !self.store.write(vec![removed(key, version)]).await? {
            return Err(late());
        }
        let finish = Finish { back: self.back(way), kept: pending.kept, query };
        let person = match plugin.ask::<Person>(FINISH, &finish).await {
            Ok(person) => Ok(self.person(way, person).await?),
            Err(error) => {
                if checkup::is_of_server(&error) {
                    log(format!("sign-in with {way}: {}", checkup::wrong_client(&error)));
                    let what = match error.code {
                        ErrorCode::Invalid => error.message,
                        _ => "signing in does not work right now".into(),
                    };
                    Err(format!("{what}. Whoever runs this server has to mend that, and its log says how"))
                } else {
                    Err(error.message)
                }
            }
        };
        match (pending.then, person) {
            (Then::Command(leaving), person) => {
                let command = format!("http://127.0.0.1:{}/", leaving.port);
                let mut command = Url::parse(&command).map_err(PluginError::internal)?;
                match person {
                    Ok(person) => {
                        let code = random()?;
                        let grant = Grant { person, challenge: leaving.challenge };
                        self.store.write(vec![new(format!("grant/{}", hash(&code)), &grant, Some(now() + CLAIMING))]).await?;
                        command.query_pairs_mut().append_pair("code", &code);
                    }
                    Err(reason) => {
                        command.query_pairs_mut().append_pair("error", &reason);
                    }
                }
                Ok(Going { url: command.into(), cookie: None })
            }
            (Then::Page { url, .. }, Ok(person)) => Ok(Going { url, cookie: Some(self.session(person).await?) }),
            (Then::Page { .. }, Err(reason)) => {
                let mut page = self.page("/sign-in");
                page.query_pairs_mut().append_pair("error", &reason);
                Ok(Going { url: page.into(), cookie: None })
            }
        }
    }

    /// Signs in a browser, and answers its cookie.
    pub async fn session(&self, person: String) -> Result<String, Refused> {
        let token = format!("{SESSION_TOKEN}{}", random()?);
        self.store.write(vec![signed_in(&token, person)]).await?;
        Ok(self.cookie(SESSION, &token, SIGNED_IN_FOR))
    }

    /// Signs in the command, and answers its token.
    pub async fn command_token(&self, person: String) -> Result<String, Refused> {
        let token = format!("{TOKEN}{}", random()?);
        self.store.write(vec![signed_in(&token, person)]).await?;
        Ok(token)
    }

    /// The account of somebody whom the service knows, made when they come for the first time.
    pub async fn person(&self, way: &str, person: Person) -> Result<String, Refused> {
        let key = format!("login/{way}/{}", person.id);
        loop {
            let connected = Connected { way: way.to_owned(), name: person.name.clone(), since: person.since };
            if let Some(login) = self.store.read::<Login>(key.clone()).await? {
                self.renamed(&login.value.person, connected).await?;
                return Ok(login.value.person);
            }
            let id = random()?;
            let somebody = Somebody { name: person.name.clone(), since: now(), made: None, ways: vec![connected] };
            let login = Login { person: id.clone() };
            let mut changes = vec![new(key.clone(), &login, None), new(format!("person/{id}"), &somebody, None)];
            changes.extend(self.own_account(&id, &person.name).await?);
            // It fails if the same person signs in twice at the same moment, or if somebody else got the name of the account.
            if self.store.write(changes).await? {
                return Ok(id);
            }
        }
    }

    /// Remembers what somebody is called now where they signed in. If something else is faster, the next time is early enough.
    async fn renamed(&self, person: &str, now: Connected) -> Result<(), Refused> {
        let key = format!("person/{person}");
        if let Some(Found { value: mut somebody, version }) = self.store.read::<Somebody>(key.clone()).await?
            && !somebody.ways.contains(&now)
        {
            somebody.ways.retain(|known| known.way != now.way);
            somebody.ways.push(now);
            self.store.write(vec![changed(key, version, &somebody)]).await?;
        }
        Ok(())
    }

    pub async fn claim(&self, claim: &Claim) -> Result<Token, Refused> {
        let refused = || Refused::unauthorized("this sign-in is over. Run `everytest login` again");
        let key = format!("grant/{}", hash(&claim.code));
        let Found { value: grant, version } = self.store.read::<Grant>(key.clone()).await?.ok_or_else(refused)?;
        if hash(&claim.secret) != grant.challenge {
            return Err(refused());
        }
        let somebody = self.store.read::<Somebody>(format!("person/{}", grant.person)).await?.ok_or_else(refused)?;
        let token = format!("{TOKEN}{}", random()?);
        if !self.store.write(vec![removed(key, version), signed_in(&token, grant.person)]).await? {
            return Err(refused());
        }
        Ok(Token { token, name: somebody.value.name })
    }

    /// The id of the person whose token it is.
    pub async fn who(&self, token: &str) -> Result<String, Refused> {
        let refused = || Refused::unauthorized("you are not signed in here. Run `everytest login`");
        let login = self.store.read::<Login>(format!("token/{}", hash(token))).await?.ok_or_else(refused)?;
        Ok(login.value.person)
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
