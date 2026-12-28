//! What an app finds around it: a display, a clipboard and a bus of its own, so that it meets neither whoever sits there nor
//! other tests.

use std::{
    env, fs, io,
    os::unix::fs::DirBuilderExt,
    path::{Path, PathBuf},
    process::Stdio,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use everytest_plugin_sdk::{PluginError, Result};
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    process::{Child, Command},
    sync::watch,
    task::spawn_blocking,
    time::{Instant, sleep, timeout},
};

use super::{
    bus::{Bus, Call, Object, Value},
    display::{Display, SIZE},
    process::serve,
    wayland::{self, Wayland},
    x11::X11,
};

const STARTS_WITHIN: Duration = Duration::from_secs(10);
const PAUSE: Duration = Duration::from_millis(2);

#[derive(Clone, Copy, Default, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    #[default]
    X11,
    Wayland,
}

pub struct Home {
    pub display: Display,
    pub bus: Bus,
    /// Counts what happened in the app and to its windows.
    pub changes: Arc<watch::Sender<u64>>,
    pub surroundings: Vec<(&'static str, String)>,
    directory: PathBuf,
    /// They end when this is dropped.
    _servers: [Child; 2],
}

/// The first line that a program says once it is ready.
async fn first_line(child: &mut Child, program: &str) -> Result<String> {
    let out = child.stdout.take().ok_or_else(|| PluginError::internal(format!("{program} has no output")))?;
    let mut line = String::new();
    let mut out = BufReader::new(out);
    let _ = timeout(STARTS_WITHIN, out.read_line(&mut line)).await;
    let line = line.trim();
    if line.is_empty() {
        return Err(PluginError::internal(format!("{program} does not start")));
    }
    Ok(line.to_owned())
}

async fn there(path: &Path) -> Result<()> {
    let end = Instant::now() + STARTS_WITHIN;
    while std::os::unix::net::UnixStream::connect(path).is_err() {
        if Instant::now() >= end {
            return Err(PluginError::internal(format!("nothing answers at {}", path.display())));
        }
        sleep(PAUSE).await;
    }
    Ok(())
}

async fn blocking<T: Send + 'static>(work: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
    spawn_blocking(work).await.map_err(PluginError::internal)?
}

impl Home {
    pub async fn new(kind: Kind) -> Result<Self> {
        static MADE: AtomicU64 = AtomicU64::new(0);
        let number = MADE.fetch_add(1, Ordering::Relaxed);
        // Sockets have to have short names.
        let directory = env::temp_dir().join(format!("everytest-{}-{number}", std::process::id()));
        fs::DirBuilder::new().mode(0o700).create(&directory).map_err(PluginError::internal)?;
        let made = Self::fill(kind, directory.clone()).await;
        if made.is_err() {
            let _ = fs::remove_dir_all(&directory);
        }
        made
    }

    async fn fill(kind: Kind, directory: PathBuf) -> Result<Self> {
        let changes = Arc::new(watch::Sender::new(0));
        let runtime = directory.display().to_string();
        let mut surroundings = vec![
            ("XDG_RUNTIME_DIR", runtime.clone()),
            // Without these, some only speak to a screen reader.
            ("ACCESSIBILITY_ENABLED", "1".into()),
            ("QT_LINUX_ACCESSIBILITY_ALWAYS_ON", "1".into()),
        ];
        let (server, display) = match kind {
            Kind::X11 => {
                let (server, name) = start_x11().await?;
                surroundings.extend([
                    ("DISPLAY", name.clone()),
                    ("WAYLAND_DISPLAY", String::new()),
                    ("XDG_SESSION_TYPE", "x11".into()),
                    ("GDK_BACKEND", "x11".into()),
                    ("QT_QPA_PLATFORM", "xcb".into()),
                ]);
                let heard = Arc::clone(&changes);
                (server, Display::X11(blocking(move || X11::connect(&name, heard)).await?))
            }
            Kind::Wayland => {
                const SOCKET: &str = "wayland-1";
                let (server, sway) = start_wayland(&directory)?;
                let socket = directory.join(SOCKET);
                there(&socket).await?;
                there(&sway).await?;
                surroundings.extend([
                    ("DISPLAY", String::new()),
                    ("WAYLAND_DISPLAY", SOCKET.into()),
                    ("XDG_SESSION_TYPE", "wayland".into()),
                    ("GDK_BACKEND", "wayland".into()),
                    ("QT_QPA_PLATFORM", "wayland".into()),
                    ("ELECTRON_OZONE_PLATFORM_HINT", "wayland".into()),
                ]);
                let heard = Arc::clone(&changes);
                (server, Display::Wayland(blocking(move || Wayland::connect(&socket, &sway, heard)).await?))
            }
        };
        let (daemon, address) = start_bus(&directory, &surroundings).await?;
        let bus = Self::listen(&address, &changes).await?;
        surroundings.push(("DBUS_SESSION_BUS_ADDRESS", address));
        Ok(Self { display, bus, changes, surroundings, directory, _servers: [server, daemon] })
    }

    /// Goes to where apps speak to assistive technology, and says that somebody listens.
    async fn listen(session: &str, changes: &Arc<watch::Sender<u64>>) -> Result<Bus> {
        let silent = |_| PluginError::invalid("nothing on this computer passes on what apps say; the package is at-spi2-core");
        let session = Bus::connect(session, Arc::default()).await?;
        let to = Object::new("org.a11y.Bus", "/org/a11y/bus");
        let call = Call { to: &to, interface: "org.a11y.Bus", member: "GetAddress", values: &[] };
        let address = session.ask(call).await.map_err(silent)?.text().unwrap_or_default();
        let bus = Bus::connect(&address, Arc::clone(changes)).await?;
        for kind in ["Object", "Window", "Document"] {
            bus.hear(&format!("org.a11y.atspi.Event.{kind}")).await?;
        }
        let registry = Object::new(REGISTRY, "/org/a11y/atspi/registry");
        for event in ["object:", "window:", "document:"] {
            let values = [Value::Text(event), Value::Texts(&[]), Value::Text("")];
            bus.ask(Call { to: &registry, interface: REGISTRY, member: "RegisterEvent", values: &values }).await?;
        }
        Ok(bus)
    }
}

pub const REGISTRY: &str = "org.a11y.atspi.Registry";

impl Drop for Home {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.directory);
    }
}

async fn start_x11() -> Result<(Child, String)> {
    let mut command = Command::new("Xvfb");
    let size = format!("{}x{}x24", SIZE.0, SIZE.1);
    command.args(["-displayfd", "1", "-screen", "0", &size, "-nolisten", "tcp", "-noreset"]).stdout(Stdio::piped());
    let mut server = serve(&mut command, "xvfb (xorg-x11-server-Xvfb on Fedora)")?;
    let number = first_line(&mut server, "Xvfb").await?;
    Ok((server, format!(":{number}")))
}

fn start_wayland(directory: &Path) -> Result<(Child, PathBuf)> {
    let write = |name: &str, content: &str| -> io::Result<PathBuf> {
        let path = directory.join(name);
        fs::write(&path, content)?;
        Ok(path)
    };
    let config = write("sway.conf", wayland::CONFIG).map_err(PluginError::internal)?;
    let socket = directory.join("sway");
    let mut command = Command::new("sway");
    command
        .arg("--config")
        .arg(config)
        .env_remove("DISPLAY")
        .env_remove("WAYLAND_DISPLAY")
        .envs([("WLR_BACKENDS", "headless"), ("WLR_LIBINPUT_NO_DEVICES", "1"), ("WLR_RENDERER", "pixman")])
        .env("XDG_RUNTIME_DIR", directory)
        .env("SWAYSOCK", &socket)
        .stdout(Stdio::null());
    Ok((serve(&mut command, "sway")?, socket))
}

async fn start_bus(directory: &Path, surroundings: &[(&'static str, String)]) -> Result<(Child, String)> {
    let mut command = Command::new("dbus-daemon");
    let address = format!("--address=unix:path={}", directory.join("bus").display());
    command.args(["--session", "--nofork", "--nopidfile", "--print-address=1", &address]).stdout(Stdio::piped());
    // What the bus starts belongs to the app as well, and must not change settings of whoever sits there.
    command.envs(surroundings.iter().filter(|(_, value)| !value.is_empty()).map(|(name, value)| (name, value)));
    for (name, _) in surroundings.iter().filter(|(_, value)| value.is_empty()) {
        command.env_remove(name);
    }
    command.env("GSETTINGS_BACKEND", "memory").env_remove("AT_SPI_BUS_ADDRESS");
    let mut daemon = serve(&mut command, "dbus-daemon (dbus on Debian and Ubuntu)")?;
    let address = first_line(&mut daemon, "dbus-daemon").await?;
    Ok((daemon, address))
}
