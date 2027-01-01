//! The files of a project that wait for its next machine. Each run may read them, and replaces them when many changed.

use std::{io::Read, path::Path};

use everytest_protocol::{PluginError, storage::Change};
use everytest_remote::{PIECES, Packing, pieces};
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
    store::{changed, new},
};

/// How long they are kept, in seconds. After that they come from the command once.
const KEPT: u64 = 30 * 24 * 60 * 60;

#[derive(Clone, Serialize, Deserialize)]
pub struct Pack {
    /// Another one each time, so that nobody reads half of two.
    name: String,
    pieces: usize,
}

fn entry_key(account: &str, project: &str) -> String {
    format!("pack/{account}/{project}")
}

/// What the names of its files begin with.
fn files(account: &str, project: Option<&str>, name: &str) -> String {
    project.map_or_else(|| format!("pack/{account}/"), |project| format!("pack/{account}/{project}/{name}"))
}

fn is_name(name: &str) -> bool {
    name.len() == 43 && name.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"-_".contains(&byte))
}

fn piece_name(pack: &str, number: &str) -> Result<String, Refused> {
    let is_piece = number.parse::<usize>().is_ok_and(|piece| piece < PIECES && piece.to_string() == number);
    if is_piece && is_name(pack) { Ok(format!("{pack}/{number}")) } else { Err(no_piece()) }
}

fn no_piece() -> Refused {
    Refused::not_found("there is no such piece")
}

impl Accounts {
    pub async fn pack(&self, key: &KeyFor) -> Result<Option<Pack>, Refused> {
        Ok(self.store.read(entry_key(&key.account, &key.project)).await?.map(|found| found.value))
    }

    pub async fn piece(&self, key: &KeyFor, pack: &str, number: &str) -> Result<Vec<u8>, Refused> {
        let name = files(&key.account, Some(&key.project), &piece_name(pack, number)?);
        self.store.fetch(name).await?.ok_or_else(no_piece)
    }

    pub async fn take_piece(&self, key: &KeyFor, run: &str, pack: &str, number: &str, bytes: &[u8]) -> Result<(), Refused> {
        let name = files(&key.account, Some(&key.project), &piece_name(pack, number)?);
        self.goes_on(key, run).await?;
        self.has_room(SPARE).await?;
        Ok(self.store.keep(name, bytes, now() + KEPT).await?)
    }

    /// Takes the pieces that were sent for the files of the project. If two runs do at once, one of them wins.
    pub async fn take_pack(&self, key: &KeyFor, run: &str, pack: Pack) -> Result<(), Refused> {
        if !is_name(&pack.name) || !(1..=PIECES).contains(&pack.pieces) {
            return Err(Refused::invalid(format!("a pack has a name and 1 to {PIECES} pieces")));
        }
        self.goes_on(key, run).await?;
        let entry = entry_key(&key.account, &key.project);
        let before = self.store.read::<Pack>(entry.clone()).await?;
        let expires = Some(now() + KEPT);
        let change = match &before {
            Some(before) => Change { expires, ..changed(entry, before.version, &pack) },
            None => new(entry, &pack, expires),
        };
        let old = if self.store.write(vec![change]).await? { before.map(|before| before.value.name) } else { Some(pack.name) };
        if let Some(old) = old {
            self.store.drop(files(&key.account, Some(&key.project), &format!("{old}/"))).await?;
        }
        // The project may have been removed in the meantime.
        if !self.has_project(&key.account, &key.project).await? {
            self.forget_packs(&key.account, Some(&key.project)).await?;
        }
        Ok(())
    }

    async fn goes_on(&self, key: &KeyFor, run: &str) -> Result<(), Refused> {
        let known = self.own(key, run).await?;
        if known.run.value.takes_more() { Ok(()) } else { Err(known.run.value.takes_nothing()) }
    }

    /// Removes the files of an account, or only those of one of its projects.
    pub async fn forget_packs(&self, account: &str, project: Option<&str>) -> Result<(), PluginError> {
        let packs = self.store.list::<Pack>(&format!("pack/{account}/")).await?;
        for (name, pack) in packs.into_iter().filter(|(name, _)| project.is_none_or(|project| project == name)) {
            self.store.write(vec![crate::store::removed(entry_key(account, &name), pack.version)]).await?;
        }
        self.store.drop(files(account, project, "")).await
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
    let Some(Pack { name, pieces }) = serde_json::from_slice(&found)? else { return Ok(()) };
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
