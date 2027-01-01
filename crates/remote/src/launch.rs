//! Gets the agent running on a machine, and first EveryTest itself if this version is not there.

use std::{
    env, fs, io,
    path::{Path, PathBuf},
    pin::pin,
    time::{Duration, SystemTime},
};

use base64::{Engine, prelude::BASE64_STANDARD};
use everytest_engine::{Error, Result, cache};
use flate2::{Compression, write::GzEncoder};
use tokio::{
    io::{AsyncBufReadExt, AsyncRead, AsyncWriteExt, BufReader},
    time::{Instant, sleep, sleep_until, timeout},
};

use crate::{
    agent::Act,
    client::{Attempt, Trouble},
    hash,
    plugin::beside,
    programs::{fetched, named},
    stream::{Stream, Told, Way},
    wire::{GREETING, Hello, WANTS},
};

/// Where a machine made for tests has releases of EveryTest, each in a folder with the name of its version.
const READY: &str = "/opt/everytest";
/// How long a machine may take to say its first word, and to take the next piece.
const PATIENCE: Duration = Duration::from_secs(30);
/// How long it waits before it shows what the connection says.
const QUIET: Duration = Duration::from_secs(3);
/// How much is sent at once.
const PIECE: usize = 64 * 1024;

/// An agent that has introduced itself.
pub struct Agent {
    pub reader: BufReader<Box<dyn AsyncRead + Send + Unpin>>,
    pub stream: Stream,
    pub hello: Hello,
}

/// Starts the agent of this very version over there. `say` tells what takes long.
pub async fn launch(way: &Way, name: &str, is_windows: bool, act: Act, say: &(dyn Fn(String) + Sync)) -> Attempt<Agent> {
    let build = build()?;
    let ready = option_env!("EVERYTEST_RELEASE").map(|version| format!("{READY}/{version}"));
    let mut scripts = [for_unix(&build, ready.as_deref(), act.name()), for_windows(&build, act.name())];
    if is_windows {
        scripts.reverse();
    }
    let mut problem = String::new();
    for script in &scripts {
        match attempt(way, script, act, name, say).await? {
            Ok(agent) => return Ok(agent),
            Err(said) => {
                let is_other_shell =
                    ["not recognized", "not found", "CommandNotFound", "syntax error"].iter().any(|text| said.contains(text));
                if problem.is_empty() {
                    problem = said;
                }
                if !is_other_shell {
                    break;
                }
            }
        }
    }
    let said = if problem.is_empty() { "the connection ended without a word".to_owned() } else { problem };
    Err(Error::Setup(format!("cannot connect to {name}:\n    {said}")).into())
}

/// The agent, or what the machine said instead.
async fn attempt(
    way: &Way,
    script: &str,
    act: Act,
    name: &str,
    say: &(dyn Fn(String) + Sync),
) -> Attempt<std::result::Result<Agent, String>> {
    let silent = |said: String| {
        let said = if said.is_empty() { said } else { format!(". What came instead:\n    {said}") };
        Error::Setup(format!("{name} did not answer within {} s{said}", PATIENCE.as_secs()))
    };
    let told = Told::default();
    let mut patience = Patience { name, say, told: told.clone(), deadline: Instant::now() + PATIENCE, has_said: false };
    let started = patience.wait(way.start(script, act.name(), told)).await;
    let mut stream = started.ok_or_else(|| silent(patience.told.text()))??;
    let mut reader = BufReader::with_capacity(PIECE, std::mem::replace(&mut stream.reader, Box::new(tokio::io::empty())));
    let mut other = String::new();
    let mut is_reached = false;
    patience.renew();
    loop {
        let mut line = Vec::new();
        let read = patience.wait(reader.read_until(b'\n', &mut line)).await;
        let read = read.ok_or_else(|| silent(said(&stream.told, &other)))?;
        if !matches!(read, Ok(1..)) {
            // What it says about its end may come a moment later.
            sleep(Duration::from_millis(100)).await;
            let said = said(&stream.told, &other);
            if is_reached {
                return Err(not_set_up(name, &said));
            }
            return Ok(Err(said));
        }
        let line = String::from_utf8_lossy(&line);
        // What a shell prints when it starts may have no end of a line.
        if let Some((_, hello)) = line.split_once(GREETING) {
            let hello = serde_json::from_str(hello).map_err(|_| Error::Setup(format!("{name} garbles what it is sent back")))?;
            return Ok(Ok(Agent { reader, stream, hello }));
        }
        if let Some(system) = line.strip_prefix(WANTS) {
            let programs = programs_for(system.trim(), name, say).await?;
            say(format!("Setting up EveryTest on {name}, once for each version"));
            let pack =
                tokio::task::spawn_blocking(move || pack(&programs)).await.map_err(|error| Error::Setup(error.to_string()))?;
            let pack = pack.map_err(|source| Error::Io { context: "cannot pack EveryTest".to_owned(), source })?;
            let sent = async {
                stream.writer.write_all(format!("{}\n", pack.len()).as_bytes()).await?;
                for piece in pack.chunks(PIECE) {
                    timeout(PATIENCE, stream.writer.write_all(piece)).await??;
                }
                stream.writer.flush().await
            };
            if let Err(error) = sent.await {
                sleep(Duration::from_millis(100)).await;
                let said = said(&stream.told, &other);
                return Err(not_set_up(name, &if said.is_empty() { error.to_string() } else { said }));
            }
            is_reached = true;
            patience.renew();
        } else if other.len() < 2000 {
            other += &line;
        }
    }
}

/// Waits for the machine `name` as long as its connection goes on saying something.
struct Patience<'s> {
    name: &'s str,
    say: &'s (dyn Fn(String) + Sync),
    told: Told,
    deadline: Instant,
    has_said: bool,
}

impl Patience<'_> {
    fn renew(&mut self) {
        self.deadline = Instant::now() + PATIENCE;
    }

    /// `None` if it was silent for too long.
    async fn wait<T>(&mut self, what: impl Future<Output = T>) -> Option<T> {
        let mut what = pin!(what);
        loop {
            tokio::select! {
                result = &mut what => return Some(result),
                () = sleep_until(self.deadline) => return None,
                () = sleep(QUIET) => {
                    // It may want something from the user, such as a visit to a page, or be busy with a download.
                    let news = self.told.news();
                    if !news.is_empty() {
                        (self.say)(if std::mem::replace(&mut self.has_said, true) {
                            format!("  {news}")
                        } else {
                            format!("Waiting for {}. Its connection says:\n    {news}", self.name)
                        });
                        self.renew();
                    }
                }
            }
        }
    }
}

fn not_set_up(name: &str, said: &str) -> Trouble {
    Error::Setup(format!("{name} answers, but EveryTest cannot be set up there:\n    {said}")).into()
}

fn said(told: &Told, other: &str) -> String {
    let told = told.text();
    if told.is_empty() { other.trim().replace('\n', "\n    ") } else { told }
}

/// What sh, or whatever other shell takes this, does over there. Shells differ in what a single quote or two backslashes in it
/// mean, so it has neither. The user's own shell starts the agent, as that knows where Node and other programs are.
/// If `ready` is there, this version is, and nothing has to be sent.
fn for_unix(build: &str, ready: Option<&str>, act: &str) -> String {
    let ready = ready.map(|ready| format!("if [ -x \"{ready}/everytest\" ]; then b=\"{ready}\"; fi; ")).unwrap_or_default();
    format!(
        "sh -c '\
         c=\"${{XDG_CACHE_HOME:-$HOME/.cache}}/everytest/builds\"; b=\"$c/{build}\"; \
         {ready}\
         if [ ! -x \"$b/everytest\" ]; then \
         echo; echo {WANTS}$(uname -s) $(uname -m); read n || exit 1; \
         mkdir -p \"$b.$$\" && head -c $n | tar xzf - -C \"$b.$$\" || {{ rm -rf \"$b.$$\"; exit 1; }}; \
         mv \"$b.$$\" \"$b\" 2>/dev/null || rm -rf \"$b.$$\"; \
         find \"$c\" -mindepth 1 -maxdepth 1 -mtime +14 -exec rm -rf {{}} +; \
         fi; \
         case \"$SHELL\" in *csh) l=-c;; *) l=-lc;; esac; \
         cd; exec \"${{SHELL:-/bin/sh}}\" $l \"exec \\\"$b/everytest\\\" agent {act}\"'"
    )
}

/// The same for Windows, encoded, so that it does not matter whether its shell is cmd or PowerShell. It reads its input as a
/// file, as the console's own stream stops when much arrives over SSH.
fn for_windows(build: &str, act: &str) -> String {
    let script = format!(
        r#"$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
trap {{ [Console]::Error.WriteLine("$_"); exit 1 }}
$c = Join-Path $HOME '.cache\everytest\builds'
$b = Join-Path $c '{build}'
if (-not (Test-Path (Join-Path $b 'everytest.exe'))) {{
  $kernel = Add-Type -PassThru -Name Kernel -Namespace EveryTest -MemberDefinition `
    '[DllImport("kernel32.dll")] public static extern IntPtr GetStdHandle(int which);'
  $handle = New-Object Microsoft.Win32.SafeHandles.SafeFileHandle($kernel::GetStdHandle(-10), $false)
  $in = New-Object IO.FileStream($handle, [IO.FileAccess]::Read)
  [Console]::Out.Write("`n{WANTS}Windows $env:PROCESSOR_ARCHITECTURE`n")
  $n = ''
  while (($byte = $in.ReadByte()) -ne 10) {{ $n += [char]$byte }}
  $left = [int]$n
  $draft = "$b.$PID"
  New-Item -ItemType Directory -Force $draft | Out-Null
  $file = [IO.File]::Create("$draft.tgz")
  $buffer = New-Object byte[] 65536
  while ($left -gt 0) {{
    $count = $in.Read($buffer, 0, [Math]::Min($left, 65536))
    if ($count -le 0) {{ exit 1 }}
    $file.Write($buffer, 0, $count)
    $left -= $count
  }}
  $file.Close()
  & "$env:SystemRoot\System32\tar.exe" -xzf "$draft.tgz" -C $draft
  if ($LASTEXITCODE) {{ throw 'tar cannot unpack EveryTest' }}
  Remove-Item "$draft.tgz"
  Move-Item $draft $b
}}
Set-Location $HOME
& (Join-Path $b 'everytest.exe') agent {act}
exit $LASTEXITCODE"#
    );
    let bytes: Vec<u8> = script.encode_utf16().flat_map(u16::to_le_bytes).collect();
    format!("powershell -NoProfile -NonInteractive -InputFormat None -EncodedCommand {}", BASE64_STANDARD.encode(bytes))
}

/// Tells one build of EveryTest from another by its content, with what it has for other systems.
pub fn build() -> Result<String> {
    let folder = beside().ok_or_else(|| Error::Setup("cannot tell where EveryTest is".into()))?;
    let mut parts = String::new();
    let mut folders = vec![folder.clone()];
    folders.extend(fs::read_dir(&folder).into_iter().flatten().flatten().map(|item| item.path()).filter(|path| is_system(path)));
    folders.sort();
    for program in folders.iter().flat_map(|folder| programs_in(folder)) {
        let about = fs::metadata(&program).ok();
        let changed = about.as_ref().and_then(|about| about.modified().ok()?.duration_since(SystemTime::UNIX_EPOCH).ok());
        parts += &format!("{program:?} {:?} {changed:?}\n", about.map(|about| about.len()));
    }
    // Reading all of them takes a moment, so it is done once for as long as they stay.
    let seen = hash(parts.as_bytes());
    let known = cache().map(|cache| cache.join("remote/build"));
    let text = known.as_ref().and_then(|known| fs::read_to_string(known).ok()).unwrap_or_default();
    if let Some((_, build)) = text.split_once(' ').filter(|(before, _)| *before == seen) {
        return Ok(build.to_owned());
    }
    let mut content = String::new();
    for program in folders.iter().flat_map(|folder| programs_in(folder)) {
        let bytes =
            fs::read(&program).map_err(|source| Error::Io { context: format!("cannot read {}", program.display()), source })?;
        content += &format!("{:?} {}\n", program.strip_prefix(&folder).unwrap_or(&program), hash(&bytes));
    }
    let build = hash(content.as_bytes())[..16].to_owned();
    if let Some(known) = known {
        let _ = known.parent().map(fs::create_dir_all);
        let _ = fs::write(known, format!("{seen} {build}"));
    }
    Ok(build)
}

/// Whether a folder has builds for another system, such as `linux-x86_64`.
fn is_system(path: &Path) -> bool {
    let name = path.file_name().and_then(|name| name.to_str()).unwrap_or_default();
    name.split_once('-').is_some_and(|(system, _)| ["linux", "macos", "windows"].contains(&system)) && path.is_dir()
}

/// EveryTest and the plugins next to it.
fn programs_in(folder: &Path) -> Vec<PathBuf> {
    let files = fs::read_dir(folder).into_iter().flatten().flatten().map(|item| item.path()).filter(|path| path.is_file());
    let mut programs: Vec<_> = files
        .filter(|path| {
            let name = path.file_name().and_then(|name| name.to_str()).unwrap_or_default();
            let name = name.strip_suffix(".exe").unwrap_or(name);
            name == "everytest" || (name.starts_with("everytest-") && !name.contains('.'))
        })
        .collect();
    programs.sort();
    programs
}

/// The programs for a machine that calls itself, for example, `Linux x86_64`.
async fn programs_for(system: &str, name: &str, say: &(dyn Fn(String) + Sync)) -> Result<Vec<PathBuf>> {
    let (system, folder) = (named(system), beside().unwrap_or_default());
    if system == named(&format!("{} {}", env::consts::OS, env::consts::ARCH)) {
        return Ok(programs_in(&folder));
    }
    let folder = folder.join(&system);
    let programs = programs_in(&folder);
    Ok(if programs.is_empty() { programs_in(&fetched(&system, name, &folder, say).await?) } else { programs })
}

fn pack(programs: &[PathBuf]) -> io::Result<Vec<u8>> {
    let mut archive = tar::Builder::new(GzEncoder::new(Vec::new(), Compression::fast()));
    for program in programs {
        let content = fs::read(program)?;
        let mut header = tar::Header::new_gnu();
        header.set_size(content.len() as u64);
        header.set_mode(0o755);
        archive.append_data(&mut header, program.file_name().unwrap_or_default(), content.as_slice())?;
    }
    archive.into_inner()?.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn nothing_is_sent_to_a_machine_that_has_this_release() {
        use std::os::unix::fs::PermissionsExt;
        let base = env::temp_dir().join(format!("everytest-ready-{}", std::process::id()));
        let ready = base.join("1.2.3");
        fs::create_dir_all(&ready).unwrap();
        let start = || {
            let script = for_unix("a-build", ready.to_str(), "serve");
            let mut shell = std::process::Command::new("sh");
            shell.args(["-c", &script]).env("HOME", &base).env("SHELL", "/bin/sh").env_remove("XDG_CACHE_HOME");
            String::from_utf8(shell.stdin(std::process::Stdio::null()).output().unwrap().stdout).unwrap()
        };
        assert!(start().contains(WANTS));
        let program = ready.join("everytest");
        fs::write(&program, "#!/bin/sh\necho it runs $*\n").unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
        let said = start();
        fs::remove_dir_all(&base).unwrap();
        assert_eq!(said, "it runs agent serve\n");
    }

    #[tokio::test(start_paused = true)]
    async fn waits_as_long_as_the_connection_says_something_new() {
        let heard = std::sync::Mutex::new(Vec::new());
        let say = |text: String| heard.lock().unwrap().push(text);
        let told = Told::default();
        let mut patience =
            Patience { name: "box", say: &say, told: told.clone(), deadline: Instant::now() + PATIENCE, has_said: false };
        let slow = async {
            for part in 1..=4 {
                told.add(&format!("part {part}"));
                sleep(PATIENCE - QUIET * 2).await;
            }
        };
        assert!(patience.wait(slow).await.is_some());
        let parts = ["Waiting for box. Its connection says:\n    part 1", "  part 2", "  part 3", "  part 4"];
        assert_eq!(*heard.lock().unwrap(), parts);

        patience.renew();
        let since = Instant::now();
        assert!(patience.wait(std::future::pending::<()>()).await.is_none());
        assert_eq!(since.elapsed(), PATIENCE);
    }
}
