//! The files of a project that wait for its next machine. Each run may read them, and replaces them when many changed.

use std::{io::Read, path::Path};

use everytest_protocol::{PluginError, storage::Change};
use everytest_remote::{NOT_KEPT, OLD, PIECES, Packing, pieces};
use reqwest::{Method, RequestBuilder};
use serde::{Deserialize, Serialize};
use tokio::{fs, task::JoinSet};

use crate::{
    accounts::{Accounts, now},
    api::KeyFor,
    client::Server,
    http::Refused,
    runs::SPARE,
    secret::random,
    store::{changed, new, removed},
};

/// How long a machine gets them, in seconds. They are removed within the day after that, which makes the 7 that we promise.
const KEPT: u64 = 6 * DAY;
const DAY: u64 = 24 * 60 * 60;
/// How many packs are removed in one step.
const AT_ONCE: usize = 20;

#[derive(Clone, Serialize, Deserialize)]
pub struct Pack {
    /// Another one each time, so that nobody reads half of two.
    name: String,
    pieces: usize,
}

#[derive(Serialize, Deserialize)]
struct Kept {
    pack: Pack,
    made: u64,
}

/// What a machine hears when it asks for the files.
#[derive(Serialize, Deserialize)]
pub struct Offer {
    /// Whether the project lets them be kept.
    keeps: bool,
    pack: Option<Pack>,
    /// It is sent again, as that is how the days begin anew. Nothing is then kept longer than it says.
    is_old: bool,
}

fn entry_key(account: &str, project: &str) -> String {
    format!("pack/{account}/{project}")
}

/// What the names of its files begin with.
fn files(account: &str, project: Option<&str>, name: &str) -> String {
    project.map_or_else(|| format!("pack/{account}/"), |project| format!("pack/{account}/{project}/{name}"))
}

/// Says on which day the files of a pack have to go. It is the same entry for each of them.
fn old_key(day: u64, pack: &str) -> String {
    format!("old-packs/{day:08}-{pack}")
}

fn is_name(name: &str) -> bool {
    name.len() == 43 && name.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"-_".contains(&byte))
}

fn piece_name(pack: &str, number: &str) -> Result<String, Refused> {
    let is_piece = number.parse::<usize>().is_ok_and(|piece| piece < PIECES && piece.to_string() == number);
    if is_piece && is_name(pack) { Ok(format!("{pack}/{number}")) } else { Err(no_piece()) }
}

fn keeps_none() -> Refused {
    Refused::conflict("no files of this project are kept")
}

fn no_piece() -> Refused {
    Refused::not_found("there is no such piece")
}

impl Accounts {
    pub async fn pack(&self, key: &KeyFor) -> Result<Offer, Refused> {
        if !self.keeps_files(&key.account, &key.project).await? {
            return Ok(Offer { keeps: false, pack: None, is_old: false });
        }
        let kept = self.store.read::<Kept>(entry_key(&key.account, &key.project)).await?.map(|found| found.value);
        let is_old = kept.as_ref().is_some_and(|kept| kept.made + DAY < now());
        Ok(Offer { keeps: true, pack: kept.map(|kept| kept.pack), is_old })
    }

    pub async fn piece(&self, key: &KeyFor, pack: &str, number: &str) -> Result<Vec<u8>, Refused> {
        let name = files(&key.account, Some(&key.project), &piece_name(pack, number)?);
        self.store.fetch(name).await?.ok_or_else(no_piece)
    }

    pub async fn take_piece(&self, key: &KeyFor, run: &str, pack: &str, number: &str, bytes: &[u8]) -> Result<(), Refused> {
        let name = files(&key.account, Some(&key.project), &piece_name(pack, number)?);
        self.may_keep(key, run).await?;
        self.has_room(SPARE).await?;
        // First, so that nothing stays whose end nobody knows.
        let whose = files(&key.account, Some(&key.project), &format!("{pack}/"));
        self.store.write(vec![new(old_key((now() + KEPT) / DAY + 1, pack), &whose, None)]).await?;
        self.store.keep(name, bytes, now() + KEPT).await?;
        self.still_keeps(key).await
    }

    /// Takes the pieces that were sent for the files of the project. If two runs do at once, one of them wins.
    pub async fn take_pack(&self, key: &KeyFor, run: &str, pack: Pack) -> Result<(), Refused> {
        if !is_name(&pack.name) || !(1..=PIECES).contains(&pack.pieces) {
            return Err(Refused::invalid(format!("a pack has a name and 1 to {PIECES} pieces")));
        }
        self.may_keep(key, run).await?;
        let entry = entry_key(&key.account, &key.project);
        let before = self.store.read::<Kept>(entry.clone()).await?;
        let expires = Some(now() + KEPT);
        let kept = Kept { pack, made: now() };
        let change = match &before {
            Some(before) => Change { expires, ..changed(entry, before.version, &kept) },
            None => new(entry, &kept, expires),
        };
        let old = if self.store.write(vec![change]).await? {
            before.map(|before| before.value.pack.name)
        } else {
            Some(kept.pack.name)
        };
        if let Some(old) = old {
            self.store.erase(files(&key.account, Some(&key.project), &format!("{old}/"))).await?;
        }
        self.still_keeps(key).await
    }

    /// Removes the files whose day has come. Where others remove them, as a bucket does by its rules, they could be late.
    pub async fn forget_old_packs(&self) -> Result<(), PluginError> {
        let today = old_key(now() / DAY, "~");
        for (name, old) in self.store.page::<String>("old-packs/", None, AT_ONCE).await? {
            let key = format!("old-packs/{name}");
            if key > today {
                break;
            }
            self.store.erase(old.value).await?;
            self.store.write(vec![removed(key, old.version)]).await?;
        }
        Ok(())
    }

    async fn may_keep(&self, key: &KeyFor, run: &str) -> Result<(), Refused> {
        let known = self.own(key, run).await?;
        if !known.run.value.takes_more() {
            return Err(known.run.value.takes_nothing());
        }
        if self.keeps_files(&key.account, &key.project).await? { Ok(()) } else { Err(keeps_none()) }
    }

    /// Somebody may have switched it off in the meantime, or removed the project, and what came after that is too much.
    async fn still_keeps(&self, key: &KeyFor) -> Result<(), Refused> {
        if self.keeps_files(&key.account, &key.project).await? {
            return Ok(());
        }
        self.forget_packs(&key.account, Some(&key.project)).await?;
        Err(keeps_none())
    }

    /// Removes the files of an account, or only those of one of its projects.
    pub async fn forget_packs(&self, account: &str, project: Option<&str>) -> Result<(), PluginError> {
        let packs = self.store.list::<Kept>(&format!("pack/{account}/")).await?;
        for (name, pack) in packs.into_iter().filter(|(name, _)| project.is_none_or(|project| project == name)) {
            self.store.write(vec![removed(entry_key(account, &name), pack.version)]).await?;
        }
        self.store.erase(files(account, project, "")).await
    }
}

/// Brings the files of a project from its server to a machine, or back. Without them everything comes from the command, so
/// nobody hears of it if that fails.
pub async fn carry() -> everytest_engine::Result<()> {
    let odd = |problem: String| everytest_engine::Error::Setup(format!("this is for EveryTest itself: {problem}"));
    let mut text = String::new();
    std::io::stdin().read_to_string(&mut text).map_err(|error| odd(error.to_string()))?;
    let Packing { tells, folder, keeps } = serde_json::from_str(&text).map_err(|error| odd(error.to_string()))?;
    let server = Server::at(&tells.server)?;
    let ask = |method: Method, rest: &str| {
        server.request(method, &format!("/v1/runs/{}/pack{rest}", tells.run)).bearer_auth(&tells.key)
    };
    let carried = if keeps { send(&ask, &folder).await } else { bring(&ask, &folder).await };
    carried.map_err(|error| odd(error.to_string()))
}

type Carried = Result<(), Box<dyn std::error::Error + Send + Sync>>;

async fn bring(ask: &impl Fn(Method, &str) -> RequestBuilder, folder: &Path) -> Carried {
    let found = ask(Method::GET, "").send().await?.error_for_status()?.bytes().await?;
    let Offer { keeps, pack, is_old } = serde_json::from_slice(&found)?;
    if !keeps {
        return Ok(fs::write(folder.join(NOT_KEPT), "").await?);
    }
    if is_old {
        fs::write(folder.join(OLD), "").await?;
    }
    let Some(Pack { name, pieces }) = pack else { return Ok(()) };
    let mut all = JoinSet::new();
    for number in 0..pieces.min(PIECES) {
        let request = ask(Method::GET, &format!("/{name}/{number}"));
        let file = folder.join(number.to_string());
        all.spawn(async move { Carried::Ok(fs::write(file, request.send().await?.error_for_status()?.bytes().await?).await?) });
    }
    while let Some(piece) = all.join_next().await {
        piece??;
    }
    Ok(())
}

async fn send(ask: &impl Fn(Method, &str) -> RequestBuilder, folder: &Path) -> Carried {
    let pack = Pack { name: random()?, pieces: pieces(folder).len() };
    let mut all = JoinSet::new();
    for (number, file) in pieces(folder).into_iter().enumerate() {
        let request = ask(Method::PUT, &format!("/{}/{number}", pack.name)).body(fs::read(file).await?);
        all.spawn(async move { Carried::Ok(request.send().await?.error_for_status().map(drop)?) });
    }
    while let Some(piece) = all.join_next().await {
        piece??;
    }
    let pack = serde_json::to_vec(&pack)?;
    ask(Method::PUT, "").header("content-type", "application/json").body(pack).send().await?.error_for_status()?;
    Ok(())
}
