//! Talks to the adb server, which knows the devices.

use std::{
    env, io,
    path::PathBuf,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use everytest_plugin_sdk::{PluginError, Result, program};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    process::Command,
    time::{Instant, sleep},
};

/// One that was just connected is not ready at once.
const READY_WITHIN: Duration = Duration::from_secs(5);

/// A program of the Android SDK.
pub fn tool(folder: &str, name: &str) -> PathBuf {
    let home = env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from).unwrap_or_default();
    let named = ["ANDROID_HOME", "ANDROID_SDK_ROOT"].into_iter().filter_map(env::var_os).map(PathBuf::from);
    let usual = ["Library/Android/sdk", "Android/Sdk", "AppData/Local/Android/Sdk"].map(|folder| home.join(folder));
    let name = &format!("{name}{}", env::consts::EXE_SUFFIX);
    let found = named.chain(usual).map(|sdk| sdk.join(folder).join(name)).find(|tool| tool.is_file());
    found.unwrap_or_else(|| name.into())
}

async fn connect() -> Result<TcpStream> {
    let port = env::var("ANDROID_ADB_SERVER_PORT").ok().and_then(|port| port.parse().ok()).unwrap_or(5037);
    if let Ok(stream) = TcpStream::connect(("127.0.0.1", port)).await {
        return Ok(stream);
    }
    let adb = tool("platform-tools", "adb");
    let started = program::output(Command::new(&adb).arg("start-server")).await;
    started
        .map_err(|error| PluginError::invalid(format!("cannot run {}: {error}; is the Android SDK installed?", adb.display())))?;
    for _ in 0..50 {
        if let Ok(stream) = TcpStream::connect(("127.0.0.1", port)).await {
            return Ok(stream);
        }
        sleep(Duration::from_millis(100)).await;
    }
    Err(PluginError::closed("the adb server did not start"))
}

fn gone(error: io::Error) -> PluginError {
    PluginError::closed(format!("the connection to the device broke: {error}"))
}

/// Reads whether the last request was accepted.
async fn accepted(stream: &mut TcpStream) -> Result<()> {
    let mut status = [0; 4];
    stream.read_exact(&mut status).await.map_err(gone)?;
    if &status == b"OKAY" {
        return Ok(());
    }
    Err(PluginError::internal(format!("adb: {}", counted(stream).await.unwrap_or_default())))
}

/// Reads a text after its length.
async fn counted(stream: &mut TcpStream) -> Result<String> {
    let mut length = [0; 4];
    stream.read_exact(&mut length).await.map_err(gone)?;
    let length = std::str::from_utf8(&length).ok().and_then(|length| usize::from_str_radix(length, 16).ok()).unwrap_or(0);
    let mut text = vec![0; length];
    stream.read_exact(&mut text).await.map_err(gone)?;
    Ok(String::from_utf8_lossy(&text).into_owned())
}

async fn ask(stream: &mut TcpStream, service: &str) -> Result<()> {
    stream.write_all(format!("{:04x}{service}", service.len()).as_bytes()).await.map_err(gone)?;
    accepted(stream).await
}

/// What the adb server itself answers.
async fn server(service: &str) -> Result<String> {
    let mut stream = connect().await?;
    ask(&mut stream, service).await?;
    counted(&mut stream).await
}

/// The devices that are ready.
pub async fn devices() -> Result<Vec<String>> {
    let list = server("host:devices").await?;
    Ok(list.lines().filter_map(|line| line.strip_suffix("\tdevice")).map(ToOwned::to_owned).collect())
}

async fn state(serial: &str) -> Result<Option<String>> {
    let list = server("host:devices").await?;
    let states = list.lines().filter_map(|line| line.split_once('\t'));
    Ok(states.into_iter().find(|(name, _)| *name == serial).map(|(_, state)| state.to_owned()))
}

/// Connects to a device in the network if it is not yet, and says what is in the way of one that is there but not ready.
pub async fn reach(serial: &str) -> Result<()> {
    let is_address = serial.rsplit_once(':').is_some_and(|(_, port)| port.parse::<u16>().is_ok());
    let mut said = String::new();
    if is_address {
        let before = state(serial).await?;
        if before.as_deref() == Some("offline") {
            // It would stay so.
            let _ = server(&format!("host:disconnect:{serial}")).await;
        }
        if before.is_none_or(|state| state == "offline") {
            said = server(&format!("host:connect:{serial}")).await?;
        }
    }
    let end = Instant::now() + READY_WITHIN;
    loop {
        let state = state(serial).await?;
        let why = match state.as_deref() {
            Some("device") => return Ok(()),
            None if is_address => {
                format!("cannot connect to {serial}: {said}. Is it in this network, with wireless debugging turned on?")
            }
            None => return Ok(()),
            Some("unauthorized" | "authorizing") => {
                format!("{serial} does not trust this computer yet. Unlock it and tap Allow where it asks about debugging")
            }
            Some(state) if state.starts_with("no permissions") => {
                format!(
                    "this user may not open the USB device {serial}: https://developer.android.com/studio/run/device#setting-up"
                )
            }
            Some("offline" | "connecting") if is_address => {
                format!("{serial} does not answer. Turn wireless debugging off and on again")
            }
            Some("offline" | "connecting") => format!("{serial} does not answer. Unlock it, unplug it and plug it in again"),
            Some(state) => format!("{serial} is not ready for tests: adb calls it \"{state}\""),
        };
        if Instant::now() >= end {
            return Err(PluginError::invalid(why));
        }
        sleep(Duration::from_millis(100)).await;
    }
}

/// What a shell on the device says next.
pub enum Said {
    Output(Vec<u8>),
    Error(Vec<u8>),
    /// It ended with this code.
    End(u8),
}

pub async fn said(shell: &mut TcpStream) -> Result<Said> {
    loop {
        let mut head = [0; 5];
        shell.read_exact(&mut head).await.map_err(gone)?;
        let mut data = vec![0; u32::from_le_bytes([head[1], head[2], head[3], head[4]]) as usize];
        shell.read_exact(&mut data).await.map_err(gone)?;
        match head[0] {
            1 => return Ok(Said::Output(data)),
            2 => return Ok(Said::Error(data)),
            3 => return Ok(Said::End(data.first().copied().unwrap_or(0))),
            _ => {}
        }
    }
}

pub struct Output {
    pub stdout: String,
    pub stderr: String,
    pub code: u8,
}

/// One device.
#[derive(Clone)]
pub struct Adb {
    pub serial: String,
}

impl Adb {
    pub fn is_wireless(&self) -> bool {
        self.serial.contains(':') || self.serial.contains("._adb-tls-")
    }

    /// A connection to a service on the device.
    pub async fn open(&self, service: &str) -> Result<TcpStream> {
        let mut stream = connect().await?;
        stream.set_nodelay(true).map_err(gone)?;
        ask(&mut stream, &format!("host:transport:{}", self.serial)).await?;
        ask(&mut stream, service).await?;
        Ok(stream)
    }

    pub async fn run(&self, command: &str) -> Result<Output> {
        let (stdout, stderr, code) = self.run_raw(command).await?;
        let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
        Ok(Output { stdout: text(&stdout), stderr: text(&stderr), code })
    }

    /// Its output, its errors and its exit code.
    async fn run_raw(&self, command: &str) -> Result<(Vec<u8>, Vec<u8>, u8)> {
        let mut stream = self.open(&format!("shell,v2,raw:{command}")).await?;
        let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
        loop {
            match said(&mut stream).await? {
                Said::Output(data) => stdout.extend(data),
                Said::Error(data) => stderr.extend(data),
                Said::End(code) => return Ok((stdout, stderr, code)),
            }
        }
    }

    /// The output of a command that has to work.
    pub async fn shell(&self, command: &str) -> Result<String> {
        let Output { stdout, stderr, code } = self.run(command).await?;
        if code == 0 {
            return Ok(stdout);
        }
        Err(PluginError::internal(format!("`{command}` failed on the device: {}{}", stdout.trim(), stderr.trim())))
    }

    /// What is in a file on the device.
    pub async fn pull(&self, path: &str) -> Result<Vec<u8>> {
        let (content, stderr, code) = self.run_raw(&format!("cat {path}")).await?;
        if code == 0 {
            return Ok(content);
        }
        Err(PluginError::internal(format!("cannot read {path}: {}", String::from_utf8_lossy(&stderr).trim())))
    }

    pub async fn push(&self, content: &[u8], path: &str) -> Result<()> {
        let mut stream = self.open("sync:").await?;
        let target = format!("{path},33188");
        let mut message = Vec::with_capacity(content.len() + 1024);
        let mut add = |name: &[u8; 4], number: usize, data: &[u8]| {
            message.extend_from_slice(name);
            message.extend_from_slice(&u32::try_from(number).unwrap_or(u32::MAX).to_le_bytes());
            message.extend_from_slice(data);
        };
        add(b"SEND", target.len(), target.as_bytes());
        content.chunks(1 << 16).for_each(|part| add(b"DATA", part.len(), part));
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
        add(b"DONE", usize::try_from(now).unwrap_or(0), &[]);
        stream.write_all(&message).await.map_err(gone)?;
        let mut answer = [0; 8];
        stream.read_exact(&mut answer).await.map_err(gone)?;
        if answer.starts_with(b"OKAY") {
            return Ok(());
        }
        let mut reason = vec![0; u32::from_le_bytes([answer[4], answer[5], answer[6], answer[7]]) as usize];
        stream.read_exact(&mut reason).await.map_err(gone)?;
        Err(PluginError::internal(format!("cannot write {path}: {}", String::from_utf8_lossy(&reason))))
    }

    /// Tells an emulator something about the world around it.
    pub async fn emulator(&self, command: &[&str]) -> Result<()> {
        let adb = tool("platform-tools", "adb");
        let said = program::output(Command::new(adb).args(["-s", &self.serial, "emu"]).args(command))
            .await
            .map_err(PluginError::internal)?;
        let answer = String::from_utf8_lossy(&said.stdout);
        if said.status.success() && !answer.contains("KO:") {
            return Ok(());
        }
        let why = String::from_utf8_lossy(&said.stderr);
        Err(PluginError::invalid(format!("{} is no emulator that can do this: {}{}", self.serial, answer.trim(), why.trim())))
    }

    /// Lets a free port of this computer lead to a socket on the device, and answers which.
    pub async fn forward(&self, socket: &str) -> Result<u16> {
        let mut stream = connect().await?;
        ask(&mut stream, &format!("host-serial:{}:forward:tcp:0;localabstract:{socket}", self.serial)).await?;
        // It answers twice: that it heard, and that it is done.
        accepted(&mut stream).await?;
        let port = counted(&mut stream).await?;
        port.trim().parse().map_err(|_| PluginError::internal(format!("adb answered `{port}`, which is no port")))
    }

    pub async fn end_forward(&self, port: u64) -> Result<()> {
        let mut stream = connect().await?;
        ask(&mut stream, &format!("host-serial:{}:killforward:tcp:{port}", self.serial)).await?;
        accepted(&mut stream).await
    }

    /// Lets `localhost:port` on the device lead to this computer.
    pub async fn reverse(&self, port: u16) -> Result<()> {
        let mut stream = self.open(&format!("reverse:forward:tcp:{port};tcp:{port}")).await?;
        accepted(&mut stream).await
    }

    pub async fn end_reverse(&self, port: u16) -> Result<()> {
        let mut stream = self.open(&format!("reverse:killforward:tcp:{port}")).await?;
        accepted(&mut stream).await
    }

    /// The port of this computer that `localhost:port` on the device leads to.
    pub async fn reversed(&self, port: u16) -> Result<Option<String>> {
        let mut stream = self.open("reverse:list-forward").await?;
        let list = counted(&mut stream).await?;
        let there = format!("tcp:{port}");
        let ways = list.lines().filter_map(|line| line.rsplit_once(' '));
        Ok(ways.into_iter().find(|(from, _)| from.ends_with(&format!(" {there}"))).map(|(_, to)| to.to_owned()))
    }
}
