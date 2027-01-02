//! Starting and stopping the host, and asking it.

use std::{
    collections::{BTreeSet, HashMap, VecDeque},
    env, fs,
    net::{Ipv4Addr, TcpListener},
    path::{Path, PathBuf},
    process::Stdio,
    sync::{
        Arc, Mutex, Weak,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use everytest_plugin_sdk::{PluginError, Result};
use everytest_web::INJECTED;
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader, Lines},
    net::TcpStream,
    process::{Child, ChildStderr, ChildStdout, Command},
    sync::{Mutex as Turns, mpsc, oneshot},
    time::{sleep, timeout},
};

use crate::{
    cookies::Cookie,
    host::{Ask, Number, Say},
    settings::Surroundings,
    tab::Tab,
};

/// How long the host may take until it has loaded WebKit.
const ANNOUNCEMENT: Duration = Duration::from_secs(30);
/// How often we look whether the inspector knows a new page, which it does not tell of.
const PAUSE: Duration = Duration::from_millis(5);

/// Who waits for an answer, in the order of the questions; nobody can any more once the host is gone.
type Waiting = Option<VecDeque<oneshot::Sender<Result<Option<Number>>>>>;

/// Lets scripts of the page tell the test something, by way of ours.
pub const TELL: &str = "globalThis.__everytest_call = (text) => {
    document.dispatchEvent(new CustomEvent('__everytest_call', { detail: String(text) }));
};";
/// `document.open()` takes all listeners away, and every new root of a document may come of it.
const HEAR: &str = "const heard = [];
const hear = (on, ...how) => {
    heard.push([on, how]);
    on.addEventListener(...how);
};
new MutationObserver(() => heard.forEach(([on, how]) => on.addEventListener(...how))).observe(document, { childList: true });";
/// What our own scripts tell of a document: where it goes without a new one, and what the page's own scripts say to the test.
const LISTEN: &str = "const early = [];
const tell = (what) => {
    if (!globalThis.__everytest_frame) return void early.push(what);
    webkit.messageHandlers.everytest.postMessage(JSON.stringify({ frame: globalThis.__everytest_frame, ...what }));
};
globalThis.__everytest_met = () => early.splice(0).forEach(tell);
hear(window, 'click', (event) => {
    const [pressed] = event.composedPath();
    if (pressed instanceof HTMLInputElement && pressed.type === 'file') globalThis.__everytest_asks = pressed;
}, true);
// A page that handles a touch itself gets no click.
for (const kind of ['touchstart', 'touchend']) hear(window, kind, (event) => {
    globalThis.__everytest_handled = event.defaultPrevented || kind === 'touchend' && globalThis.__everytest_handled;
});
hear(document, '__everytest_call', ({ detail }) => tell({ call: detail }));
const moved = () => tell({ url: location.href });
for (const event of ['popstate', 'hashchange']) hear(window, event, moved);
// Comes before the address changes.
navigation.addEventListener('navigate', ({ destination }) => destination.sameDocument && queueMicrotask(moved));";

/// WebKit has no word for having nothing to do.
const IDLE: &str = "globalThis.requestIdleCallback ??= (ring) => requestAnimationFrame(() => setTimeout(ring));";

/// Carries on what a page lets be dragged. GTK would take it from the pointer of a screen, which there is none of.
const DRAG: &str = "{
    let carried = null;
    const tell = (to, kind, { clientX, clientY, screenX, screenY, ctrlKey, shiftKey, altKey, metaKey }) => {
        const about = { clientX, clientY, screenX, screenY, ctrlKey, shiftKey, altKey, metaKey };
        const event = new DragEvent(kind, {
            ...about, bubbles: true, composed: true, cancelable: !['dragleave', 'dragend'].includes(kind), dataTransfer: carried.data,
        });
        return !to.dispatchEvent(event);
    };
    const move = (event) => {
        const [over] = event.composedPath();
        tell(carried.source, 'drag', event);
        if (over !== carried.over) {
            const left = carried.over;
            carried.over = over;
            tell(over, 'dragenter', event);
            if (left?.isConnected) tell(left, 'dragleave', event);
        }
        carried.isWanted = tell(over, 'dragover', event);
    };
    const end = (event) => {
        // The one move there was may have begun it.
        if (!carried.over) move(event);
        if (carried.over) tell(carried.over, carried.isWanted ? 'drop' : 'dragleave', event);
        tell(carried.source, 'dragend', event);
        carried = null;
        const hush = (event) => event.stopImmediatePropagation();
        addEventListener('click', hush, true);
        setTimeout(() => removeEventListener('click', hush, true));
    };
    const does = { mousemove: move, mouseup: end };
    for (const kind of ['mousemove', 'mouseup', 'mouseover', 'mouseout', 'mouseenter', 'mouseleave', 'pointermove', 'pointerup',
        'pointerover', 'pointerout', 'pointerenter', 'pointerleave']) {
        hear(window, kind, (event) => {
            if (!carried || !event.isTrusted) return;
            event.stopImmediatePropagation();
            does[kind]?.(event);
        }, true);
    }
    hear(window, 'dragstart', (event) => {
        if (!event.isTrusted) return;
        const start = (event) => {
            if (event.defaultPrevented) return;
            event.preventDefault();
            const data = new DataTransfer();
            for (const type of event.dataTransfer.types) data.setData(type, event.dataTransfer.getData(type));
            carried = { source: event.composedPath()[0], data, over: null, isWanted: false };
        };
        // After those of the page, which may forbid it.
        addEventListener('dragstart', start, { once: true });
    }, true);
}";

/// What every document runs in our world before its own scripts.
pub fn early() -> String {
    format!("{IDLE}\n{INJECTED}\n{{\n{HEAR}\n{LISTEN}\n{DRAG}\n}}")
}

/// Who hears of what.
#[derive(Default)]
struct Routes {
    tabs: HashMap<Number, Weak<Tab>>,
    /// What came for pages that nobody has joined yet.
    early: HashMap<Number, Vec<Say>>,
    /// Hears of pages that others opened: the page, and who opened it.
    newcomers: Option<mpsc::UnboundedSender<(Number, Number)>>,
    /// Who asked for the cookies, in turn.
    cookies: VecDeque<oneshot::Sender<Vec<Cookie>>>,
}

impl Routes {
    fn take_in(&mut self, news: Say) -> Option<(Arc<Tab>, Say)> {
        let page = match &news {
            Say::Opened { page, opener } => {
                let told = self.newcomers.as_ref().map(|newcomers| newcomers.send((*page, *opener)));
                return told.and(None);
            }
            Say::Cookies { .. } => {
                if let (Some(asker), Say::Cookies { cookies }) = (self.cookies.pop_front(), news) {
                    let _ = asker.send(cookies);
                }
                return None;
            }
            Say::Closed { page }
            | Say::Crashed { page }
            | Say::Deciding { page }
            | Say::LoadFailed { page, .. }
            | Say::Dialog { page, .. }
            | Say::WantsFiles { page, .. }
            | Say::Called { page, .. }
            | Say::Download { page, .. }
            | Say::DownloadOver { page, .. } => *page,
            Say::Ready | Say::Done { .. } | Say::Failed { .. } => return None,
        };
        match self.tabs.get(&page) {
            Some(tab) => tab.upgrade().map(|tab| (tab, news)),
            None => {
                self.early.entry(page).or_default().push(news);
                None
            }
        }
    }
}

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
    routes: Arc<Mutex<Routes>>,
    /// How many dots a pixel has in it.
    pub dots: u32,
    /// Where the inspector listens.
    pub place: String,
    /// The pages of the inspector that we have joined.
    joined: Turns<BTreeSet<u64>>,
    folder: PathBuf,
}

impl Browser {
    /// Starts a host where `around` holds.
    pub async fn launch(screen: &Screen, around: &Surroundings) -> Result<Self> {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let folder = env::temp_dir().join(format!("everytest-webkit-{}-{number}", std::process::id()));
        fs::create_dir_all(&folder).map_err(PluginError::internal)?;
        match start(screen, around, &folder).await {
            Ok((process, lines, asks, place)) => {
                let waiting = Arc::new(Mutex::new(Some(VecDeque::new())));
                let routes = Arc::<Mutex<Routes>>::default();
                tokio::spawn(listen(lines, Arc::clone(&waiting), Arc::clone(&routes)));
                Ok(Self {
                    process: Turns::new(process),
                    asks,
                    waiting,
                    routes,
                    dots: around.dots,
                    place,
                    joined: Turns::default(),
                    folder,
                })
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
        crate::trace("h>", &String::from_utf8_lossy(&line));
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

    /// Has `tab` hear of what happens in the page `number`, also of what did until now.
    pub fn follow(&self, number: Number, tab: &Arc<Tab>) {
        let early = {
            let mut routes = self.routes.lock().unwrap();
            routes.tabs.insert(number, Arc::downgrade(tab));
            routes.early.remove(&number)
        };
        early.into_iter().flatten().for_each(|news| tab.notice(news));
    }

    /// Hears of pages that other pages open from now on: each page, and who opened it.
    pub fn watch(&self) -> mpsc::UnboundedReceiver<(Number, Number)> {
        let (sender, receiver) = mpsc::unbounded_channel();
        self.routes.lock().unwrap().newcomers = Some(sender);
        receiver
    }

    /// Every cookie that the pages have.
    pub async fn cookies(&self) -> Result<Vec<Cookie>> {
        let (tell, told) = oneshot::channel();
        self.routes.lock().unwrap().cookies.push_back(tell);
        self.ask(&Ask::TellCookies).await?;
        told.await.map_err(|_| gone())
    }

    pub fn is_gone(&self) -> bool {
        self.waiting.lock().unwrap().is_none()
    }

    /// Leaves out all pages that there are, as their session is over.
    pub async fn forget_paths(&self) -> Result<()> {
        let mut joined = self.joined.lock().await;
        joined.extend(paths(&self.place).await?.into_iter().map(|(number, _)| number));
        Ok(())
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
    crate::trace("<l", &answer.split("<body").last().unwrap_or_default().replace('\n', " "));
    let number = |rest: &str| {
        let mut parts = rest.split('/');
        let (connection, number) = (parts.next()?, parts.next()?.parse().ok()?);
        let kind: String = parts.next()?.chars().take_while(char::is_ascii_alphanumeric).collect();
        Some((number, format!("/socket/{connection}/{number}/{kind}")))
    };
    Ok(answer.split("socket/").skip(1).filter_map(number).collect())
}

type Started = (Child, Lines<BufReader<ChildStdout>>, mpsc::UnboundedSender<Vec<u8>>, String);

async fn start(screen: &Screen, around: &Surroundings, folder: &Path) -> Result<Started> {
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
        .env("GDK_SCALE", around.dots.to_string())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    if let Some(zone) = &around.zone {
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
        Ok(_) => {
            // It is of no use, and says no more once it is gone.
            let _ = process.kill().await;
            return Err(PluginError::invalid(said.await.unwrap_or_default()));
        }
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
        crate::trace("!!", &line);
        if !line.trim().is_empty() {
            last = line;
        }
    }
    last
}

async fn listen(mut lines: Lines<BufReader<ChildStdout>>, waiting: Arc<Mutex<Waiting>>, routes: Arc<Mutex<Routes>>) {
    while let Ok(Some(line)) = lines.next_line().await {
        crate::trace("<h", &line);
        let answer = match serde_json::from_str(&line) {
            Ok(Say::Done { page }) => Ok(page),
            Ok(Say::Failed { why }) => Err(PluginError::internal(why)),
            Ok(news) => {
                let told = routes.lock().unwrap().take_in(news);
                if let Some((tab, news)) = told {
                    tab.notice(news);
                }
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
    let Routes { tabs, .. } = std::mem::take(&mut *routes.lock().unwrap());
    for tab in tabs.into_values().filter_map(|tab| tab.upgrade()) {
        tab.end();
    }
}

fn gone() -> PluginError {
    PluginError::closed("WebKit is gone")
}
