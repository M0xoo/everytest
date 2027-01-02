//! Reads `server.yml`.

use std::{
    collections::BTreeMap,
    fs,
    io::ErrorKind,
    net::SocketAddr,
    path::{Path, PathBuf},
};

use everytest_engine::{Error, Result};
use everytest_remote::read_yaml;
use reqwest::{Client, ClientBuilder, redirect::Policy};
use serde::Deserialize;
use serde_json::{Map, Value};
use url::Url;

use crate::limits::Limits;

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
struct File {
    listen: SocketAddr,
    address: Option<String>,
    #[serde(default = "on")]
    on: String,
    #[serde(default = "keep_runs")]
    keep_runs: u32,
    storage: Chosen,
    files: Option<Chosen>,
    #[serde(default)]
    sign_in: BTreeMap<String, Chosen>,
    #[serde(default)]
    ci: BTreeMap<String, Chosen>,
    #[serde(default)]
    connections: BTreeMap<String, Chosen>,
    #[serde(default)]
    chats: BTreeMap<String, Chosen>,
    #[serde(default)]
    alerts: BTreeMap<String, Chosen>,
    machines: Option<Chosen>,
    #[serde(default)]
    limits: Limits,
    #[serde(default)]
    private_webhooks: bool,
    #[serde(default)]
    clock: Clock,
}

/// Who sees to what has to happen without anybody asking, such as ending a machine whose run went silent.
#[derive(Clone, Copy, Default, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Clock {
    #[default]
    Own,
    /// Something calls `POST /v1/clock` about once a minute, as the server only goes on while it answers.
    Outside,
}

fn on() -> String {
    "everytest".into()
}

fn keep_runs() -> u32 {
    30
}

/// A plugin, and what it gets told.
#[derive(Deserialize)]
pub struct Chosen {
    pub plugin: String,
    /// What people read, if not the name it has in the file.
    pub title: Option<String>,
    #[serde(flatten)]
    pub options: Map<String, Value>,
}

/// The branch whose failures an alert is for.
#[derive(Deserialize)]
pub struct Watched {
    /// Each with its account, such as `acme/shop`.
    #[serde(rename = "watch")]
    pub projects: Vec<String>,
    #[serde(default = "main_branch")]
    pub branch: String,
}

impl Watched {
    pub fn is_for(&self, project: &str, branch: &str) -> bool {
        self.branch == branch && self.projects.iter().any(|watched| watched == project)
    }
}

fn main_branch() -> String {
    "main".into()
}

pub struct Config {
    /// Where the file is.
    pub directory: PathBuf,
    pub listen: SocketAddr,
    /// How others reach this server, if not at `listen`.
    pub address: Option<Url>,
    /// What `--on` calls it.
    pub on: String,
    /// For how many days.
    pub keep_runs: u32,
    pub storage: Chosen,
    /// Where files are, if not in the storage.
    pub files: Option<Chosen>,
    pub sign_in: BTreeMap<String, Chosen>,
    pub ci: BTreeMap<String, Chosen>,
    /// What tells pull requests of their runs, each with the name in `ci` that it is for.
    pub connections: BTreeMap<String, (String, Chosen)>,
    /// What writes to channels of chats.
    pub chats: BTreeMap<String, Chosen>,
    /// What keeps something open as long as a branch fails, each with what it watches.
    pub alerts: BTreeMap<String, (Watched, Chosen)>,
    pub machines: Option<Chosen>,
    pub limits: Limits,
    /// Whether webhooks may lead into the network that this server is in.
    pub private_webhooks: bool,
    pub clock: Clock,
}

impl Config {
    /// How others reach this server, which listens at `here`.
    pub fn reached_at(&self, here: SocketAddr) -> Result<Url> {
        match &self.address {
            Some(address) => Ok(address.clone()),
            None if here.ip().is_loopback() && here.port() != 0 => {
                Url::parse(&format!("http://{here}")).map_err(|error| Error::Setup(error.to_string()))
            }
            None => Err(Error::Setup("`address` has to say how others reach this server, such as https://tests.acme.com".into())),
        }
    }
}

pub fn read(file: &Path) -> Result<Config> {
    let text = fs::read_to_string(file).map_err(|source| {
        let more = if source.kind() == ErrorKind::PermissionDenied { " without sudo in front" } else { "" };
        Error::Io { context: format!("cannot read {}{more}", file.display()), source }
    })?;
    let directory = file.parent().filter(|parent| !parent.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let directory = directory
        .canonicalize()
        .map_err(|source| Error::Io { context: format!("cannot open {}", directory.display()), source })?;
    parse(&text, directory).map_err(|problem| Error::Setup(format!("{}{problem}", file.display())))
}

fn parse(text: &str, directory: PathBuf) -> std::result::Result<Config, String> {
    let File {
        listen,
        address,
        on,
        keep_runs,
        storage,
        files,
        sign_in,
        ci,
        connections,
        chats,
        alerts,
        machines,
        limits,
        private_webhooks,
        clock,
    } = serde_json::from_value(read_yaml(text)?).map_err(|error| format!(": {error}"))?;
    if let Some(odd) = sign_in
        .keys()
        .chain(ci.keys())
        .chain(connections.keys())
        .chain(chats.keys())
        .chain(alerts.keys())
        .find(|name| !name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'))
    {
        return Err(format!(": the name {odd:?} can only have small letters, digits and -"));
    }
    let mut told = BTreeMap::new();
    for (name, mut chosen) in connections {
        let of = match chosen.options.remove("ci") {
            Some(Value::String(of)) => of,
            Some(_) => return Err(format!(": `ci` of the connection {name} has to be a name below `ci`")),
            None => name.clone(),
        };
        if !ci.contains_key(&of) {
            return Err(format!(
                ": the connection {name} needs {of} below `ci`, as only its jobs prove which repository they are of"
            ));
        }
        told.insert(name, (of, chosen));
    }
    let mut watching = BTreeMap::new();
    for (name, mut chosen) in alerts {
        let options = ["watch", "branch"].into_iter().filter_map(|option| chosen.options.remove_entry(option)).collect();
        let watched = serde_json::from_value::<Watched>(Value::Object(options)).ok();
        let watched = watched.filter(|watched| {
            !watched.projects.is_empty() && watched.projects.iter().all(|project| project.split('/').count() == 2)
        });
        let watched = watched.ok_or_else(|| {
            format!(": the alert {name} needs the projects that it is for, such as `watch: [acme/shop]`, and can have a `branch`")
        })?;
        watching.insert(name, (watched, chosen));
    }
    let wrong = || ": `address` has to begin with https://, as people send their tokens there".to_owned();
    let address = match address {
        Some(text) => Some(Url::parse(&text).ok().filter(|url| url.has_host() && is_safe(url)).ok_or_else(wrong)?),
        None => None,
    };
    let none = [
        ("longest", limits.longest == 0),
        ("requests", limits.requests == 0),
        ("keep-runs", keep_runs == 0),
        ("runs", limits.runs == Some(0)),
        ("machines", limits.machines == Some(0)),
    ];
    if let Some((name, _)) = none.iter().find(|(_, is_none)| *is_none) {
        return Err(format!(": `{name}` has to be at least 1"));
    }
    if let Some(tell) = &limits.tell
        && !is_safe(tell)
    {
        return Err(": `tell` has to begin with https://".into());
    }
    Ok(Config {
        directory,
        listen,
        address,
        on,
        keep_runs,
        storage,
        files,
        sign_in,
        ci,
        connections: told,
        chats,
        alerts: watching,
        machines,
        limits,
        private_webhooks,
        clock,
    })
}

/// Whether nobody on the way can read what is sent there.
pub fn is_safe(address: &Url) -> bool {
    address.scheme() == "https" || (address.scheme() == "http" && is_here(address))
}

/// What asks `address`. On this computer it does not go through a proxy.
pub fn client(address: &Url) -> ClientBuilder {
    let client = Client::builder().redirect(Policy::none());
    if is_here(address) { client.no_proxy() } else { client }
}

/// Whether it leads to this computer.
pub fn is_here(address: &Url) -> bool {
    address.host_str().is_some_and(everytest_protocol::is_here)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = "
listen: 127.0.0.1:4300
address: https://tests.acme.com
storage: { plugin: storage, file: everytest.db }
sign-in:
  github: { plugin: oauth, title: GitHub, service: github, client-id: abc, client-secret: { secret: GITHUB_SECRET } }
";

    #[test]
    fn reads_the_plugins_and_what_they_get() {
        let config = parse(TEXT, PathBuf::new()).unwrap();
        assert_eq!((config.storage.plugin.as_str(), &config.storage.options["file"]), ("storage", &"everytest.db".into()));
        assert_eq!(config.sign_in["github"].title.as_deref(), Some("GitHub"));
        assert_eq!(config.sign_in["github"].options.len(), 3);
    }

    #[test]
    fn says_what_is_wrong() {
        let problem = |text: String| parse(&text, PathBuf::new()).err().unwrap();
        assert!(problem(TEXT.replace("https:", "http:")).contains("https://"));
        assert!(problem(TEXT.replace("https://", "")).contains("has to begin with https://"));
        assert!(problem(TEXT.replace("listen", "listn")).contains("listn"));
        assert!(problem(format!("{TEXT}limits: {{ minuts: 3 }}")).contains("minuts"));
        for name in ["longest", "requests", "runs", "machines"] {
            assert!(problem(format!("{TEXT}limits: {{ {name}: 0 }}")).contains(name));
        }
        assert!(problem(format!("{TEXT}keep-runs: 0")).contains("keep-runs"));
        assert!(problem(format!("{TEXT}limits: {{ tell: \"http://acme.com/\" }}")).contains("tell"));
        assert!(problem(TEXT.replace("  github", "  Git/Hub")).contains("Git/Hub"));
        assert!(problem(format!("{TEXT}connections: {{ github: {{ plugin: github }} }}")).contains("needs github below `ci`"));
        for wrong in ["", ", watch: []", ", watch: [shop]", ", watch: acme/shop", ", watch: [acme/shop], branch: 1"] {
            assert!(
                problem(format!("{TEXT}alerts: {{ jira: {{ plugin: jira{wrong} }} }}")).contains("such as `watch: [acme/shop]`")
            );
        }
    }
}
