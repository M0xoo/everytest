//! Copies of all that a server keeps, and which version of EveryTest wrote it.
//!
//! A copy is a folder with `server.yml`, what the plugins wrote, and `about.json`, which goes in last: without it the copy is not
//! whole. The secrets that `server.yml` only names are not in it.

use std::{
    fs,
    path::{Path, PathBuf},
};

use everytest_engine::{Error, Result};
use serde::{Deserialize, Serialize};
use tokio::net::TcpListener;

use crate::{
    accounts::now,
    config::{self, Config},
    limits::day,
    setup::named,
    store::{Store, changed, new},
};

/// What the entries look like. A change that an older server would misread or lose adds 1, and [`ready`] brings what is there along.
const FORMAT: u32 = 1;
const KEY: &str = "server/version";
const ABOUT: &str = "about.json";
const CONFIG: &str = "server.yml";
/// The copy that an update makes. There is one, that of the last update.
const BEFORE_UPDATE: &str = "before-update";

#[derive(Serialize, Deserialize)]
struct Written {
    format: u32,
    /// The version of EveryTest.
    by: String,
}

impl Written {
    fn here() -> Self {
        Self { format: FORMAT, by: env!("CARGO_PKG_VERSION").into() }
    }

    fn is_known(&self) -> Result<()> {
        if self.format <= FORMAT {
            return Ok(());
        }
        let here = env!("CARGO_PKG_VERSION");
        let how = "Install that version or a newer one, or go back to a backup that this one made";
        Err(Error::Setup(format!("this was written by EveryTest {}, which is newer than this one, {here}. {how}", self.by)))
    }
}

/// Sees whether this version can work with what is there, and keeps a copy of it if another one was here before.
pub async fn ready(store: &Store, directory: &Path, config: &Path) -> Result<()> {
    let unread = |error| Error::Setup(format!("the storage cannot be read: {error}"));
    let here = Written::here();
    let change = match store.read::<Written>(KEY.into()).await.map_err(unread)? {
        Some(found) if found.value.by == here.by && found.value.format == FORMAT => return Ok(()),
        Some(found) => {
            found.value.is_known()?;
            // A server whose storage has backups of its own may have no folder that it can write to.
            if store.can_copy().await.map_err(unread)? {
                let to = directory.join(BEFORE_UPDATE);
                if to.exists() {
                    fs::remove_dir_all(&to)
                        .map_err(|source| Error::Io { context: format!("cannot remove {}", to.display()), source })?;
                }
                copy(store, config, &to).await?;
                println!("  updated from {} to {}. What was there before is in {}", found.value.by, here.by, to.display());
            }
            changed(KEY.into(), found.version, &here)
        }
        None => new(KEY.into(), &here, None),
    };
    // If another server of the same version was faster, it is written too.
    store.write(vec![change]).await.map_err(unread)?;
    Ok(())
}

/// Says no if a newer version was here.
pub async fn is_known(store: &Store) -> Result<()> {
    let found = store.read::<Written>(KEY.into()).await;
    let found = found.map_err(|error| Error::Setup(format!("the storage cannot be read: {error}")))?;
    found.map_or(Ok(()), |found| found.value.is_known())
}

/// Copies everything to a new folder. The server can go on meanwhile.
pub async fn backup(config: &Path, to: Option<PathBuf>) -> Result<()> {
    let to = to.unwrap_or_else(|| format!("everytest-backup-{}-{}", day(now()), now() % (24 * 60 * 60)).into());
    let config = &named(config);
    let Config { storage, files, directory, .. } = config::read(config)?;
    let plugin = storage.plugin.clone();
    let store = Store::open(storage, files, &directory).await?;
    if !store.can_copy().await.map_err(|error| Error::Setup(error.to_string()))? {
        return Err(Error::Setup(format!("the plugin {plugin} makes no backups. Its own service has to")));
    }
    copy(&store, config, &to).await?;
    println!("  wrote {}. Keep it on another computer, and the secrets that {CONFIG} names in a safe place", to.display());
    Ok(())
}

async fn copy(store: &Store, config: &Path, to: &Path) -> Result<()> {
    let failed = |source| Error::Io { context: format!("cannot write {}", to.display()), source };
    let mut folder = fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut folder, 0o700);
    folder.create(to).map_err(failed)?;
    let copied = async {
        // Plugins work in another folder.
        let folder = to.canonicalize().map_err(failed)?;
        store.copy(&folder).await.map_err(|error| Error::Setup(format!("the backup failed: {error}")))?;
        fs::copy(config, to.join(CONFIG)).map_err(failed)?;
        let about = serde_json::to_vec_pretty(&Written::here()).map_err(|error| Error::Setup(error.to_string()))?;
        fs::write(to.join(ABOUT), about).map_err(failed)
    };
    let copied = copied.await;
    if copied.is_err() {
        let _ = fs::remove_dir_all(to);
    }
    copied
}

/// Brings a backup back. With `replace` it takes the place of what is there.
pub async fn restore(config: &Path, from: &Path, replace: bool) -> Result<()> {
    let about = fs::read(from.join(ABOUT)).ok().and_then(|about| serde_json::from_slice::<Written>(&about).ok());
    about
        .ok_or_else(|| Error::Setup(format!("{} is no whole backup of `everytest server backup`", from.display())))?
        .is_known()?;
    let failed = |source| Error::Io { context: format!("cannot write {}", config.display()), source };
    let is_new = !config.exists();
    if is_new {
        fs::copy(from.join(CONFIG), config).map_err(failed)?;
    }
    let restored = bring_back(config, from, replace).await;
    if restored.is_err() && is_new {
        let _ = fs::remove_file(config);
    }
    restored?;
    #[cfg(unix)]
    crate::service::hand_over(config)?;
    println!("  brought back {}. Now start the server", from.display());
    if !is_new {
        println!("  {} stayed as it was. The one of the backup is {}", config.display(), from.join(CONFIG).display());
    }
    Ok(())
}

async fn bring_back(config: &Path, from: &Path, replace: bool) -> Result<()> {
    let Config { listen, storage, files, directory, .. } = config::read(config)?;
    if let Err(error) = TcpListener::bind(listen).await
        && error.kind() == std::io::ErrorKind::AddrInUse
    {
        return Err(Error::Setup(format!("something listens on {listen}. If it is the server, stop it first")));
    }
    let store = Store::open(storage, files, &directory).await?;
    let from = from.canonicalize().map_err(|source| Error::Io { context: format!("cannot open {}", from.display()), source })?;
    store.restore(&from, replace).await.map_err(|error| Error::Setup(format!("nothing was brought back: {error}")))
}
