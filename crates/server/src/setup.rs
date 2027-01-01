//! From nothing to a server: `everytest server setup`.

use std::{
    env,
    fs::{self, File},
    io::{self, IsTerminal, Write},
    net::SocketAddr,
    path::{Path, PathBuf},
    time::Duration,
};

use everytest_engine::{Error, Result};
use everytest_protocol::PluginError;
use tokio::{
    net::{TcpListener, lookup_host},
    time::{sleep, timeout},
};
use url::Url;

#[cfg(unix)]
use crate::service;
use crate::{
    checkup,
    config::{self, Config, is_safe},
    owner::{self, GOOD_FOR},
    store::Store,
};

const PORT: u16 = 4300;
/// With less than this, in bytes, the disk is full after a few runs with pictures.
const ENOUGH_ROOM: u64 = 1 << 30;

/// What is asked for if it is missing here.
pub struct Answers {
    pub address: Option<String>,
    pub listen: Option<SocketAddr>,
    pub name: Option<String>,
    /// Whether it starts with the computer.
    pub service: bool,
}

/// Writes the file `config`, and shows how to go on.
pub async fn setup(config: &Path, answers: Answers) -> Result<()> {
    if answers.service { write(&service_file()?, answers).await } else { write(config, answers).await }
}

#[cfg(unix)]
pub use service::{named, start_of as start};

#[cfg(not(unix))]
pub fn start(_: &Path) -> &'static str {
    "everytest server"
}

#[cfg(not(unix))]
pub fn named(config: &Path) -> PathBuf {
    config.to_owned()
}

/// The file of a server that starts with the computer, which has a folder of its own.
#[cfg(unix)]
fn service_file() -> Result<PathBuf> {
    let config = service::config();
    if !config.exists() {
        service::prepare()?;
    }
    Ok(config)
}

#[cfg(not(unix))]
fn service_file() -> Result<PathBuf> {
    Err(Error::Setup("a service needs Linux with systemd. Leave --service out, and start the server yourself".into()))
}

async fn write(config: &Path, answers: Answers) -> Result<()> {
    if config.exists() {
        return Err(Error::Setup(format!(
            "{} is there already, and stays as it is. `{}` makes a new link for the owner",
            config.display(),
            command("link ", config)
        )));
    }
    let asks = io::stdin().is_terminal() && io::stdout().is_terminal();
    let address = match answers.address {
        Some(address) => read_address(&address).map_err(Error::Setup)?,
        None if asks => ask_address()?,
        None => {
            let example = "--address https://tests.acme.com, or --address http://localhost:4300 for this computer only";
            return Err(Error::Setup(format!("say how others reach this server: {example}")));
        }
    };
    let name = match answers.name {
        Some(name) => name,
        None if asks => ask("Your name", &user())?,
        None => user(),
    };
    let listen = answers.listen.unwrap_or_else(|| listen_for(&address));

    can_listen(listen, &address).await?;
    let directory = config.parent().filter(|parent| !parent.as_os_str().is_empty()).unwrap_or(Path::new("."));
    has_room(directory)?;
    let is_known = is_known(&address).await;

    let context = || format!("cannot write {}", config.display());
    let mut file = File::create_new(config).map_err(|source| Error::Io { context: context(), source })?;
    let written = file.write_all(text(listen, &address).as_bytes()).map_err(|source| Error::Io { context: context(), source });
    let link = match written {
        Ok(()) => make_link(config, Some(name)).await,
        Err(error) => Err(error),
    };
    #[cfg(unix)]
    let link = link.and_then(|link| if answers.service { service::start().map(|()| link) } else { Ok(link) });
    // Nothing is left half done, so that the same command can be tried again.
    let link = link.inspect_err(|_| drop(fs::remove_file(config)))?;

    // So that what comes next finds it. If it takes longer, its log says why.
    for _ in 0..50 {
        if !answers.service || checkup::answers(listen).await {
            break;
        }
        sleep(Duration::from_millis(200)).await;
    }

    println!("  wrote {}", config.display());
    if !is_known {
        let host = address.host_str().unwrap_or_default();
        println!("  ! {host} is not known on this computer. Give it an address in your DNS, or others cannot reach the server");
    }
    if answers.service {
        println!("  the server runs, and starts with this computer. What it says: journalctl -u everytest\n");
    } else {
        println!("\n  Start the server, and leave it running:\n\n    {}\n", command("", config));
    }
    show(&link);
    Ok(())
}

/// Makes a new link for the owner, and shows it.
pub async fn link(config: &Path, name: Option<String>) -> Result<()> {
    let config = named(config);
    let read = config::read(&config)?;
    let (listen, address) = (read.listen, read.reached_at(read.listen)?);
    let store = Store::open(read.storage, read.files, &read.directory).await?;
    if checkup::is_elsewhere(&store, listen, &address).await {
        let wrong = "is not where this server is, so the link does not work yet. Correct `address` in";
        println!("  ! {address} {wrong} {}, or your DNS", config.display());
    }
    drop(store);
    show(&make_link(&config, name).await?);
    Ok(())
}

async fn make_link(config: &Path, name: Option<String>) -> Result<String> {
    let read = config::read(config)?;
    let address = read.reached_at(read.listen)?;
    let Config { storage, files, directory, .. } = read;
    let store = Store::open(storage, files, &directory).await?;
    let told = |error: PluginError| Error::Setup(error.to_string());
    let name = match name {
        Some(name) => name,
        None => owner::name(&store).await.map_err(told)?.unwrap_or_else(user),
    };
    owner::make(&store, &address, name).await.map_err(told)
}

fn show(link: &str) {
    println!("  Sign in as the owner. This link works once, within {GOOD_FOR} minutes:\n\n    {link}\n");
    println!("  Open it in a browser, or give it to the command on your computer: everytest login --link <link>");
}

/// The command for this file, which only has to be named if it is not the usual one.
fn command(act: &str, config: &Path) -> String {
    let file = if config == Path::new("server.yml") { String::new() } else { config.display().to_string() };
    format!("everytest server {act}{file}").trim_end().to_owned()
}

fn text(listen: SocketAddr, address: &Url) -> String {
    let address = address.as_str().trim_end_matches('/');
    format!(
        "# What each line means, and how your team signs in: https://everytest.dev/docs/server/
listen: \"{listen}\"
address: {}
storage: {{ plugin: storage, file: everytest.db }}
",
        serde_json::json!(address)
    )
}

fn read_address(given: &str) -> std::result::Result<Url, String> {
    let wrong = |problem: &str| format!("{given} {problem}");
    let url = Url::parse(given).ok().filter(|url| url.has_host());
    let url = url.ok_or_else(|| wrong("is no address, such as https://tests.acme.com"))?;
    if !is_safe(&url) {
        return Err(wrong("has to begin with https://, as people send their tokens there. Only http://localhost needs none"));
    }
    if url.path() != "/" || url.query().is_some() || url.fragment().is_some() || !url.username().is_empty() {
        return Err(wrong("has to end after the name and the port"));
    }
    Ok(url)
}

fn ask_address() -> Result<Url> {
    println!("  How will others reach this server? An address such as https://tests.acme.com,");
    println!("  or leave it as it is to try the server on this computer only.");
    loop {
        match read_address(&ask("Address", &format!("http://localhost:{PORT}"))?) {
            Ok(address) => return Ok(address),
            Err(problem) => println!("  ! {problem}"),
        }
    }
}

fn ask(what: &str, usual: &str) -> Result<String> {
    print!("  {what} [{usual}]: ");
    let mut answer = String::new();
    let read = io::stdout().flush().and_then(|()| io::stdin().read_line(&mut answer));
    if read.map_err(|source| Error::Io { context: "cannot read your answer".into(), source })? == 0 {
        return Err(Error::Setup("stopped, and nothing was written".into()));
    }
    let answer = answer.trim();
    Ok(if answer.is_empty() { usual } else { answer }.to_owned())
}

fn user() -> String {
    let name = ["SUDO_USER", "USER", "USERNAME"].iter().find_map(|name| env::var(name).ok().filter(|name| !name.is_empty()));
    name.unwrap_or_else(|| "owner".into())
}

/// With an address for others, a proxy with the certificate is in front, on this computer.
fn listen_for(address: &Url) -> SocketAddr {
    let port = if address.scheme() == "http" { address.port_or_known_default().unwrap_or(PORT) } else { PORT };
    SocketAddr::from(([127, 0, 0, 1], port))
}

async fn can_listen(listen: SocketAddr, address: &Url) -> Result<()> {
    let Err(source) = TcpListener::bind(listen).await else { return Ok(()) };
    if source.kind() != io::ErrorKind::AddrInUse {
        return Err(Error::Io { context: format!("cannot listen on {listen}; choose another with --listen"), source });
    }
    let mut next = listen;
    let mut instead = String::new();
    for port in listen.port().saturating_add(1)..listen.port().saturating_add(100) {
        next.set_port(port);
        if TcpListener::bind(next).await.is_ok() {
            instead = if address.scheme() == "http" {
                format!("--address http://localhost:{port}")
            } else {
                format!("--listen {next}")
            };
            break;
        }
    }
    let port = listen.port();
    Err(Error::Setup(format!("another program uses port {port} already. End it, or take a port that is free: {instead}")))
}

/// Whether the name leads anywhere yet.
async fn is_known(address: &Url) -> bool {
    let Some(host) = address.host_str() else { return false };
    let host = host.trim_matches(['[', ']']);
    timeout(Duration::from_secs(5), lookup_host((host, 443))).await.is_ok_and(|found| found.is_ok())
}

pub fn has_room(directory: &Path) -> Result<()> {
    is_enough(room_in(directory), directory)
}

fn is_enough(room: Option<u64>, directory: &Path) -> Result<()> {
    match room {
        Some(room) if room < ENOUGH_ROOM => Err(Error::Setup(format!(
            "only {} MB are free in {}, and the runs of a team need 1 GB at least. Make room, or take another disk",
            room >> 20,
            directory.canonicalize().unwrap_or_else(|_| PathBuf::from(directory)).display()
        ))),
        _ => Ok(()),
    }
}

/// How many bytes are free, if this system says so.
#[cfg(unix)]
fn room_in(directory: &Path) -> Option<u64> {
    use std::{ffi::CString, mem::MaybeUninit, os::unix::ffi::OsStrExt};

    let directory = CString::new(directory.as_os_str().as_bytes()).ok()?;
    let mut found = MaybeUninit::<libc::statvfs>::uninit();
    // SAFETY: the path ends with a zero, and what is found is only read when the call has filled it in.
    let found = unsafe {
        if libc::statvfs(directory.as_ptr(), found.as_mut_ptr()) != 0 {
            return None;
        }
        found.assume_init()
    };
    // Smaller numbers on a Mac than on Linux.
    #[allow(clippy::useless_conversion)]
    Some(u64::from(found.f_bavail) * u64::from(found.f_frsize))
}

#[cfg(not(unix))]
fn room_in(_: &Path) -> Option<u64> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_an_address_that_tokens_can_be_sent_to() {
        for good in ["https://tests.acme.com", "https://tests.acme.com:8443/", "http://localhost:4300", "http://127.0.0.1:1"] {
            assert!(read_address(good).is_ok(), "{good}");
        }
        for bad in
            ["tests.acme.com", "localhost:4300", "http://tests.acme.com", "https://acme.com/tests", "https://me@acme.com", ""]
        {
            assert!(read_address(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn listens_where_the_address_or_its_proxy_leads() {
        let listen = |address: &str| listen_for(&read_address(address).unwrap()).to_string();
        assert_eq!(listen("http://localhost:4400"), "127.0.0.1:4400");
        assert_eq!(listen("https://tests.acme.com:8443"), "127.0.0.1:4300");
        assert_eq!(listen("https://localhost:8443"), "127.0.0.1:4300");
    }

    #[test]
    fn says_when_the_disk_is_almost_full() {
        assert!(is_enough(Some(ENOUGH_ROOM), Path::new(".")).is_ok());
        assert!(is_enough(Some(300 << 20), Path::new(".")).unwrap_err().to_string().contains("only 300 MB"));
        #[cfg(unix)]
        assert!(room_in(Path::new(".")).is_some_and(|room| room > 0));
    }
}
