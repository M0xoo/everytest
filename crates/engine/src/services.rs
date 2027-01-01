//! Servers that a plugin starts for one run, such as a database, and what the app and the tests get to know about them.

use std::{
    collections::HashMap,
    net::IpAddr,
    path::{Path, PathBuf},
    time::Duration,
};

use everytest_protocol::{ActionKind, Method, PluginError, Setup, from_json, to_json};
use tokio::{task::JoinSet, time::timeout};
use url::Url;

use crate::{
    Error, Result,
    ground::{Ground, Service},
    keeper,
    output::Console,
    plugin::{Plugin, content, is_ours, locate},
    trust::{self, Named},
};

/// What a plugin answers with where its server is.
const ADDRESS: &str = "address";
/// What an address is made of.
const PARTS: [&str; 5] = ["host", "port", "user", "password", "name"];
/// How long a server may take, which can be an image to download first.
const PATIENCE: Duration = Duration::from_secs(600);
/// How long it may take to end.
const GOODBYE: Duration = Duration::from_secs(10);

/// The server ends with the plugin.
pub struct Served {
    plugin: Plugin,
}

impl Served {
    /// Waits until the plugin has cleaned up: nothing of a run is there after it.
    pub async fn stop(self) {
        self.plugin.hang_up(GOODBYE).await;
    }
}

/// Asks once for all programs that `ground` names and that did not come with EveryTest. CI goes by the lock file.
pub fn agree(ground: &Ground, by: &Path) -> Result<()> {
    if std::env::var_os("CI").is_some() {
        return Ok(());
    }
    let mut foreign = Vec::new();
    for Service { plugin, .. } in &ground.services {
        if let Some(program) = locate(plugin, &ground.folder).filter(|program| !is_ours(program)) {
            foreign.push((plugin, read(plugin, &ground.folder, &program)?));
        }
    }
    let named: Vec<_> = foreign.iter().map(|(name, content)| Named { name, content, by }).collect();
    trust::agree_to_all(&named)?;
    named.iter().try_for_each(|named| trust::lock(named, None))
}

/// Starts all services of `ground` at once, and answers with what `{name.url}` and the like stand for.
pub async fn start(
    ground: &Ground,
    env: &HashMap<String, String>,
    console: &Console,
) -> Result<(Vec<Served>, Vec<(String, String)>)> {
    let mut starting = JoinSet::new();
    for service in ground.services.clone() {
        console.error_line(format_args!("  Starting the service {}", service.name));
        let (folder, env, console) = (ground.folder.clone(), env.clone(), console.clone());
        starting.spawn(async move {
            let started = serve(&service, folder, env, &console).await;
            started.map_err(|problem| Error::Setup(format!("the service `{}` did not start: {problem}", service.name)))
        });
    }
    let (mut served, mut known) = (Vec::new(), ground.known.clone());
    for password in answers(&known).filter_map(password) {
        console.mask().add(&password);
    }
    while let Some(started) = starting.join_next().await {
        let (plugin, places) = started.map_err(|error| Error::Setup(error.to_string()))??;
        served.push(plugin);
        known.extend(places);
    }
    Ok((served, known))
}

/// The same for tests that run elsewhere, which get to know it as [`Ground::known`].
pub async fn start_beside(ground: &Ground, env: &HashMap<String, String>) -> Result<(Vec<Served>, Vec<(String, String)>)> {
    start(ground, env, &Console::default()).await
}

/// The addresses of those that are only reached from this computer.
pub fn places(known: &[(String, String)]) -> Vec<String> {
    let is_near = |host: &str| {
        host == "localhost" || host.trim_matches(['[', ']']).parse().is_ok_and(|address: IpAddr| address.is_loopback())
    };
    let mut places: Vec<_> = answers(known)
        .filter_map(|answer| {
            let url = parsed(answer)?;
            let host = url.host_str().filter(|host| is_near(host))?;
            Some(format!("{host}:{}", url.port_or_known_default()?))
        })
        .collect();
    places.sort();
    places.dedup();
    places
}

/// What the plugins said, without the parts of it.
fn answers(known: &[(String, String)]) -> impl Iterator<Item = &str> {
    let is_part = |name: &str| name.trim_end_matches('}').rsplit_once('.').is_some_and(|(_, part)| PARTS.contains(&part));
    known.iter().filter(move |(name, _)| !is_part(name)).map(|(_, answer)| answer.as_str())
}

fn password(address: &str) -> Option<String> {
    parsed(address)?.password().filter(|password| !password.is_empty()).map(ToOwned::to_owned)
}

async fn serve(
    service: &Service,
    folder: PathBuf,
    env: HashMap<String, String>,
    console: &Console,
) -> std::result::Result<(Served, Vec<(String, String)>), String> {
    let Service { name, plugin: called, options, asks } = service;
    let program = locate(called, &folder).ok_or_else(|| format!("there is no plugin \"{called}\""))?;
    if !is_ours(&program) {
        let content = read(called, &folder, &program).map_err(|error| error.to_string())?;
        // Who runs tests on another machine agreed on their own.
        let goes_by_lock = env.contains_key("CI") || env.contains_key("EVERYTEST_ON");
        let named = Named { name: called, content: &content, by: &folder.join("everytest.yml") };
        trust::check(&named, goes_by_lock).map_err(|error| error.to_string())?;
    }
    let plugin = Plugin::start(&program, called).await.map_err(|error| error.to_string())?;
    if !plugin.manifest.actions.iter().any(|action| action.name == ADDRESS) {
        return Err(format!("the plugin {called} has no action `{ADDRESS}`, so it is not for services"));
    }
    plugin.manifest.accepts(options.keys()).map_err(|error| error.message)?;
    for ask in asks {
        if !plugin.manifest.actions.iter().any(|action| action.name == *ask && action.kind == ActionKind::Read) {
            return Err(format!(
                "there is no `{{{name}.{ask}}}`, as the plugin {called} has no action `{ask}` that reads something"
            ));
        }
    }
    let mut options = options.clone();
    keeper::fill(&mut options, &env, |value| console.mask().add(value)).await?;
    let options = Some(to_json(&options).map_err(|error| error.message)?);
    let setup = Setup { directory: folder, env, options, timeout: None };
    let asking = async {
        let (session, _) = plugin.open(&setup).await?;
        let mut answers = Vec::new();
        for action in [ADDRESS].into_iter().chain(asks.iter().map(String::as_str)) {
            answers.push(from_json::<String>(plugin.ask(Method::Call, Some(session), Some(action), &()).await?.as_deref())?);
        }
        Ok(answers)
    };
    let answers = timeout(PATIENCE, asking).await.map_err(|_| format!("it was not ready after {} s", PATIENCE.as_secs()))?;
    let answers = answers.map_err(|error: PluginError| error.message)?;
    for password in answers.iter().filter_map(|answer| password(answer)) {
        console.mask().add(&password);
    }
    let asked = asks.iter().cloned().zip(answers[1..].iter().cloned());
    let parts = parts(&answers[0]).into_iter().map(|(part, value)| (part.to_owned(), value));
    let known = parts.chain(asked).map(|(part, value)| (format!("{{{name}.{part}}}"), value)).collect();
    Ok((Served { plugin }, known))
}

fn read(name: &str, folder: &Path, program: &Path) -> Result<Vec<u8>> {
    content(name, folder, program).map_err(Error::io(format!("cannot read {}", program.display())))
}

/// An address and what it is made of. Not every one has a scheme: that of Kafka is `127.0.0.1:9092`.
fn parts(address: &str) -> Vec<(&'static str, String)> {
    let mut parts = vec![("url", address.to_owned())];
    if let Some(url) = parsed(address) {
        parts.extend([
            ("host", url.host_str().unwrap_or_default().to_owned()),
            ("port", url.port_or_known_default().map(|port| port.to_string()).unwrap_or_default()),
            ("user", url.username().to_owned()),
            ("password", url.password().unwrap_or_default().to_owned()),
            ("name", url.path().trim_matches('/').to_owned()),
        ]);
    }
    parts
}

fn parsed(address: &str) -> Option<Url> {
    if address.contains("://") { Url::parse(address) } else { Url::parse(&format!("tcp://{address}")) }.ok()
}

#[cfg(test)]
mod tests {
    use super::{parts, places};

    #[test]
    fn takes_an_address_apart() {
        let values = |address| parts(address).into_iter().map(|(_, value)| value).collect::<Vec<_>>();
        let postgres = "postgres://owner:word@127.0.0.1:5499/shop";
        assert_eq!(values(postgres), [postgres, "127.0.0.1", "5499", "owner", "word", "shop"]);
        assert_eq!(values("127.0.0.1:9092"), ["127.0.0.1:9092", "127.0.0.1", "9092", "", "", ""]);
    }

    #[test]
    fn names_those_that_only_this_computer_reaches() {
        let known = |address: &str| {
            let parts = parts(address).into_iter();
            parts.map(|(part, value)| (format!("{{db.{part}}}"), value)).collect::<Vec<_>>()
        };
        for host in ["127.0.0.1", "localhost", "[::1]"] {
            assert_eq!(places(&known(&format!("postgres://owner:word@{host}:5499/shop"))), [format!("{host}:5499")]);
        }
        assert!(places(&known("postgres://owner:word@db.example.com:5432/shop")).is_empty());
        let mut queue = known("amqp://guest:word@127.0.0.1:5672/");
        queue.push(("{db.management}".into(), "http://guest:word@127.0.0.1:15672/".into()));
        queue.push(("{db.greeting}".into(), "hello there".into()));
        assert_eq!(places(&queue), ["127.0.0.1:15672", "127.0.0.1:5672"]);
    }
}
