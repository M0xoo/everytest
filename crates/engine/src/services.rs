//! Servers that a plugin starts for one run, such as a database, and what the app and the tests get to know about them.

use std::{
    collections::HashMap,
    net::IpAddr,
    path::{Path, PathBuf},
    time::Duration,
};

use everytest_protocol::{Method, Setup, from_json, to_json};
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
    for (_, password) in known.iter().filter(|(name, value)| name.ends_with(".password}") && !value.is_empty()) {
        console.mask().add(password);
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

/// The ports of what is only reached from this computer, and their addresses here.
pub fn ports(known: &[(String, String)]) -> HashMap<u16, String> {
    let of = |name: &str| known.iter().find(|(known, _)| known == name).map(|(_, value)| value.as_str());
    let hosts = known.iter().filter_map(|(name, host)| Some((name.strip_suffix(".host}")?, host)));
    let near = hosts.filter(|(_, host)| {
        *host == "localhost" || host.trim_matches(['[', ']']).parse().is_ok_and(|address: IpAddr| address.is_loopback())
    });
    near.filter_map(|(name, host)| {
        let port = of(&format!("{name}.port}}"))?.parse().ok()?;
        Some((port, format!("{host}:{port}")))
    })
    .collect()
}

async fn serve(
    service: &Service,
    folder: PathBuf,
    env: HashMap<String, String>,
    console: &Console,
) -> std::result::Result<(Served, Vec<(String, String)>), String> {
    let Service { name, plugin: called, options } = service;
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
    let mut options = options.clone();
    keeper::fill(&mut options, &env, |value| console.mask().add(value)).await?;
    let options = Some(to_json(&options).map_err(|error| error.message)?);
    let setup = Setup { directory: folder, env, options, timeout: None };
    let asking = async {
        let (session, _) = plugin.open(&setup).await?;
        from_json::<String>(plugin.ask(Method::Call, Some(session), Some(ADDRESS), &()).await?.as_deref())
    };
    let address = timeout(PATIENCE, asking).await.map_err(|_| format!("it was not ready after {} s", PATIENCE.as_secs()))?;
    let address = address.map_err(|error| error.message)?;
    let parts = parts(&address);
    if let Some((_, password)) = parts.iter().find(|(part, value)| *part == "password" && !value.is_empty()) {
        console.mask().add(password);
    }
    let places = parts.into_iter().map(|(part, value)| (format!("{{{name}.{part}}}"), value)).collect();
    Ok((Served { plugin }, places))
}

fn read(name: &str, folder: &Path, program: &Path) -> Result<Vec<u8>> {
    content(name, folder, program).map_err(Error::io(format!("cannot read {}", program.display())))
}

/// An address and what it is made of. Not every one has a scheme: that of Kafka is `127.0.0.1:9092`.
fn parts(address: &str) -> Vec<(&'static str, String)> {
    let full = if address.contains("://") { address.to_owned() } else { format!("tcp://{address}") };
    let mut parts = vec![("url", address.to_owned())];
    if let Ok(url) = Url::parse(&full) {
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

#[cfg(test)]
mod tests {
    use super::{parts, ports};

    #[test]
    fn takes_an_address_apart() {
        let values = |address| parts(address).into_iter().map(|(_, value)| value).collect::<Vec<_>>();
        let postgres = "postgres://owner:word@127.0.0.1:5499/shop";
        assert_eq!(values(postgres), [postgres, "127.0.0.1", "5499", "owner", "word", "shop"]);
        assert_eq!(values("127.0.0.1:9092"), ["127.0.0.1:9092", "127.0.0.1", "9092", "", "", ""]);
    }

    #[test]
    fn names_the_ports_that_only_this_computer_reaches() {
        let known = |address: &str| {
            let parts = parts(address).into_iter();
            parts.map(|(part, value)| (format!("{{db.{part}}}"), value)).collect::<Vec<_>>()
        };
        for host in ["127.0.0.1", "localhost", "[::1]"] {
            let found = ports(&known(&format!("postgres://owner:word@{host}:5499/shop")));
            assert_eq!(found.into_iter().collect::<Vec<_>>(), [(5499, format!("{host}:5499"))]);
        }
        assert!(ports(&known("postgres://owner:word@db.example.com:5432/shop")).is_empty());
    }
}
