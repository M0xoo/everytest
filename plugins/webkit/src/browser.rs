//! Starting and stopping the host, and asking it.

use std::{
    collections::{BTreeSet, VecDeque},
    env, fs,
    net::{Ipv4Addr, TcpListener},
    path::{Path, PathBuf},
    process::Stdio,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use everytest_plugin_sdk::{PluginError, Result};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader, Lines},
    net::TcpStream,
    process::{Child, ChildStderr, ChildStdout, Command},
    sync::{Mutex as Turns, mpsc, oneshot},
    time::{sleep, timeout},
};

use crate::host::{Ask, Number, Say};

/// How long the host may take until it has loaded WebKit.
const ANNOUNCEMENT: Duration = Duration::from_secs(30);
/// How often we look whether the inspector knows a new page, which it does not tell of.
const PAUSE: Duration = Duration::from_millis(5);

/// Who waits for an answer, in the order of the questions; nobody can any more once the host is gone.
type Waiting = Option<VecDeque<oneshot::Sender<Result<Option<Number>>>>>;

/// A screen that nobody sees.
pub struct Screen {
    name: String,
    _process: Child,
}

impl Screen {
    pub async fn start() -> Result<Self> {
        let mut process = Command::new("Xvfb")
            .args(["-displayfd", "1", "-screen", "0", "1920x1080x24", "-nolisten", "tcp"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .map_err(|error| PluginError::invalid(format!("WebKitGTK needs Xvfb, of the package xvfb: {error}")))?;
        let output = process.stdout.take().ok_or_else(|| PluginError::internal("Xvfb has no output"))?;
        let number = timeout(ANNOUNCEMENT, BufReader::new(output).lines().next_line()).await;
        match number {
            Ok(Ok(Some(number))) => Ok(Self { name: format!(":{}", number.trim()), _process: process }),
            _ => Err(PluginError::internal("Xvfb did not start")),
        }
    }
}

pub struct Browser {
    process: Turns<Child>,
    asks: mpsc::UnboundedSender<Vec<u8>>,
    waiting: Arc<Mutex<Waiting>>,
    /// Where the inspector listens.
    pub place: String,
    /// The pages of the inspector that we have joined.
    joined: Turns<BTreeSet<u64>>,
    folder: PathBuf,
}

impl Browser {
    /// Starts a host in the time zone `zone`, and has `hear` take in what it tells, then nothing at the end.
    pub async fn launch(screen: &Screen, zone: Option<&str>, hear: impl Fn(Option<Say>) + Send + 'static) -> Result<Self> {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let folder = env::temp_dir().join(format!("everytest-webkit-{}-{number}", std::process::id()));
        fs::create_dir_all(&folder).map_err(PluginError::internal)?;
        match start(screen, zone, &folder).await {
            Ok((process, lines, asks, place)) => {
                let waiting = Arc::new(Mutex::new(Some(VecDeque::new())));
                tokio::spawn(listen(lines, Arc::clone(&waiting), hear));
                Ok(Self { process: Turns::new(process), asks, waiting, place, joined: Turns::default(), folder })
            }
            Err(error) => {
                let _ = fs::remove_dir_all(&folder);
                Err(error)
            }
        }
    }

    pub async fn stop(&self) {
        // Killing it fails only when it is already gone.
        let _ = self.process.lock().await.kill().await;
        let _ = fs::remove_dir_all(&self.folder);
    }

    /// Has the host do something. What is asked first is done first.
    pub async fn ask(&self, ask: &Ask) -> Result<Option<Number>> {
        let mut line = serde_json::to_vec(ask).map_err(PluginError::internal)?;
        line.push(b'\n');
        let (sender, receiver) = oneshot::channel();
        {
            let mut waiting = self.waiting.lock().unwrap();
            let waiting = waiting.as_mut().ok_or_else(gone)?;
            self.asks.send(line).map_err(|_| gone())?;
            waiting.push_back(sender);
        }
        receiver.await.unwrap_or_else(|_| Err(gone()))
    }

    /// The path of the page that the inspector has longest of those nobody joined. Pages are to be joined in the order they came.
    pub async fn next_path(&self) -> Result<String> {
        let mut joined = self.joined.lock().await;
        let look = async {
            loop {
                let known = paths(&self.place).await?;
                if let Some((number, path)) = known.into_iter().filter(|(number, _)| !joined.contains(number)).min() {
                    joined.insert(number);
                    return Ok(path);
                }
                sleep(PAUSE).await;
            }
        };
        timeout(ANNOUNCEMENT, look)
            .await
            .unwrap_or_else(|_| Err(PluginError::timeout("the inspector of WebKit does not show the page")))
    }
}

/// The pages that the inspector has, by their numbers.
async fn paths(place: &str) -> Result<Vec<(u64, String)>> {
    let asked = async {
        let mut stream = TcpStream::connect(place).await?;
        stream.write_all(format!("GET / HTTP/1.1\r\nHost: {place}\r\nConnection: close\r\n\r\n").as_bytes()).await?;
        let mut answer = String::new();
        stream.read_to_string(&mut answer).await.map(|_| answer)
    };
    let answer = asked.await.map_err(PluginError::internal)?;
    let number = |rest: &str| {
        let mut parts = rest.split('/');
        let (connection, number) = (parts.next()?, parts.next()?.parse().ok()?);
        let kind: String = parts.next()?.chars().take_while(char::is_ascii_alphanumeric).collect();
        Some((number, format!("/socket/{connection}/{number}/{kind}")))
    };
    Ok(answer.split("/socket/").skip(1).filter_map(number).collect())
}

type Started = (Child, Lines<BufReader<ChildStdout>>, mpsc::UnboundedSender<Vec<u8>>, String);

async fn start(screen: &Screen, zone: Option<&str>, folder: &Path) -> Result<Started> {
    let free = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).and_then(|free| free.local_addr());
    let place = free.map_err(PluginError::internal)?.to_string();
    let ours = env::current_exe().map_err(PluginError::internal)?;
    let mut command = Command::new(ours);
    command
        .arg("host")
        .env("WEBKIT_INSPECTOR_HTTP_SERVER", &place)
        .env("DISPLAY", &screen.name)
        .env("GDK_BACKEND", "x11")
        // With others, WebKit waits for D-Bus while D-Bus waits for WebKit.
        .env("GSETTINGS_BACKEND", "memory")
        .env("GIO_USE_NETWORK_MONITOR", "base")
        .env("NO_AT_BRIDGE", "1")
        .env("XDG_CACHE_HOME", folder.join("cache"))
        .env("XDG_DATA_HOME", folder.join("data"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    if let Some(zone) = zone {
        command.env("TZ", zone);
    }
    let mut process = command.spawn().map_err(PluginError::internal)?;
    let (Some(mut input), Some(output), Some(errors)) = (process.stdin.take(), process.stdout.take(), process.stderr.take())
    else {
        return Err(PluginError::internal("the host of WebKit cannot be talked to"));
    };
    let said = tokio::spawn(last_words(errors));
    let mut lines = BufReader::new(output).lines();
    match timeout(ANNOUNCEMENT, lines.next_line()).await {
        Ok(Ok(Some(line))) if matches!(serde_json::from_str(&line), Ok(Say::Ready)) => {}
        Ok(_) => return Err(PluginError::invalid(said.await.unwrap_or_default())),
        Err(_) => return Err(PluginError::timeout("WebKitGTK did not start")),
    }
    let (asks, mut asked) = mpsc::unbounded_channel::<Vec<u8>>();
    tokio::spawn(async move {
        while let Some(line) = asked.recv().await {
            if input.write_all(&line).await.is_err() {
                break;
            }
        }
    });
    Ok((process, lines, asks, place))
}

/// Reads all that the host complains of, as it would stop at a full pipe. Answers the last of it.
async fn last_words(errors: ChildStderr) -> String {
    let mut lines = BufReader::new(errors).lines();
    let mut last = String::from("WebKitGTK ended at once");
    while let Ok(Some(line)) = lines.next_line().await {
        if !line.trim().is_empty() {
            last = line;
        }
    }
    last
}

async fn listen(mut lines: Lines<BufReader<ChildStdout>>, waiting: Arc<Mutex<Waiting>>, hear: impl Fn(Option<Say>)) {
    while let Ok(Some(line)) = lines.next_line().await {
        let answer = match serde_json::from_str(&line) {
            Ok(Say::Done { page }) => Ok(page),
            Ok(Say::Failed { why }) => Err(PluginError::internal(why)),
            Ok(news) => {
                hear(Some(news));
                continue;
            }
            Err(_) => continue,
        };
        let next = waiting.lock().unwrap().as_mut().and_then(VecDeque::pop_front);
        if let Some(next) = next {
            let _ = next.send(answer);
        }
    }
    waiting.lock().unwrap().take();
    hear(None);
}

fn gone() -> PluginError {
    PluginError::closed("WebKit is gone")
}
