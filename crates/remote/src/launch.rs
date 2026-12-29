//! Gets the agent running on a machine, and first EveryTest itself if this version is not there.

use std::{
    env, fs, io,
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

use base64::{Engine, prelude::BASE64_STANDARD};
use everytest_engine::{Error, Result, cache};
use flate2::{Compression, write::GzEncoder};
use tokio::{
    io::{AsyncBufReadExt, AsyncRead, AsyncWriteExt, BufReader},
    time::timeout,
};

use crate::{
    agent::Act,
    client::Attempt,
    hash,
    plugin::beside,
    stream::{Stream, Told, Way},
    wire::{GREETING, Hello, WANTS},
};

/// How long a machine may take to say its first word, and to take the next piece.
const PATIENCE: Duration = Duration::from_secs(30);
/// How much is sent at once.
const PIECE: usize = 64 * 1024;

/// An agent that has introduced itself.
pub struct Agent {
    pub reader: BufReader<Box<dyn AsyncRead + Send + Unpin>>,
    pub stream: Stream,
    pub hello: Hello,
}

/// Starts the agent of this very version over there. `say` tells what takes long.
pub async fn launch(way: &Way, name: &str, is_windows: bool, act: Act, say: &dyn Fn(String)) -> Attempt<Agent> {
    let build = build()?;
    let mut scripts = [for_unix(&build, act.name()), for_windows(&build, act.name())];
    if is_windows {
        scripts.reverse();
    }
    let mut problem = String::new();
    for script in &scripts {
        match attempt(way, script, name, say).await? {
            Ok(agent) => return Ok(agent),
            Err(said) => {
                let is_other_shell = ["not recognized", "not found", "CommandNotFound"].iter().any(|text| said.contains(text));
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
    Err(Error::Setup(format!("cannot reach {name}:\n    {said}")).into())
}

/// The agent, or what the machine said instead.
async fn attempt(way: &Way, script: &str, name: &str, say: &dyn Fn(String)) -> Attempt<std::result::Result<Agent, String>> {
    let silent = |_| Error::Setup(format!("{name} did not answer within {} s", PATIENCE.as_secs()));
    let mut stream = timeout(PATIENCE, way.start(script)).await.map_err(silent)??;
    let mut reader = BufReader::with_capacity(PIECE, std::mem::replace(&mut stream.reader, Box::new(tokio::io::empty())));
    let mut other = String::new();
    loop {
        let mut line = Vec::new();
        let read = timeout(PATIENCE, reader.read_until(b'\n', &mut line)).await.map_err(silent)?;
        if !matches!(read, Ok(1..)) {
            // What it says about its end may come a moment later.
            tokio::time::sleep(Duration::from_millis(100)).await;
            return Ok(Err(said(&stream.told, &other)));
        }
        let line = String::from_utf8_lossy(&line);
        if let Some(hello) = line.strip_prefix(GREETING) {
            let hello = serde_json::from_str(hello).map_err(|_| Error::Setup(format!("{name} garbles what it is sent back")))?;
            return Ok(Ok(Agent { reader, stream, hello }));
        }
        if let Some(system) = line.strip_prefix(WANTS) {
            let programs = programs_for(system.trim(), name)?;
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
                return Ok(Err(format!("{}\n    ({error} while EveryTest was sent)", said(&stream.told, &other))));
            }
        } else if other.len() < 2000 {
            other += &line;
        }
    }
}

fn said(told: &Told, other: &str) -> String {
    let told = told.text();
    if told.is_empty() { other.trim().replace('\n', "\n    ") } else { told }
}

/// What sh, or whatever other shell takes this, does over there. Shells differ in what a single quote or two backslashes in it
/// mean, so it has neither. The user's own shell starts the agent, as that knows where Node and other programs are.
fn for_unix(build: &str, act: &str) -> String {
    format!(
        "sh -c '\
         c=\"${{XDG_CACHE_HOME:-$HOME/.cache}}/everytest/builds\"; b=\"$c/{build}\"; \
         if [ ! -x \"$b/everytest\" ]; then \
         echo; echo {WANTS}$(uname -s) $(uname -m); read n || exit 1; \
         mkdir -p \"$b.$$\" && head -c $n | tar xzf - -C \"$b.$$\" || {{ rm -rf \"$b.$$\"; exit 1; }}; \
         mv \"$b.$$\" \"$b\" 2>/dev/null || rm -rf \"$b.$$\"; \
         find \"$c\" -mindepth 1 -maxdepth 1 -mtime +14 -exec rm -rf {{}} +; \
         fi; \
         cd; exec \"${{SHELL:-/bin/sh}}\" -lc \"exec \\\"$b/everytest\\\" agent {act}\"'"
    )
}

/// The same for Windows, encoded, so that it does not matter whether its shell is cmd or PowerShell.
fn for_windows(build: &str, act: &str) -> String {
    let script = format!(
        r#"$ErrorActionPreference = 'Stop'
$c = Join-Path $HOME '.cache\everytest\builds'
$b = Join-Path $c '{build}'
if (-not (Test-Path (Join-Path $b 'everytest.exe'))) {{
  $in = [Console]::OpenStandardInput()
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
  tar -xzf "$draft.tgz" -C $draft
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
fn build() -> Result<String> {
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
fn programs_for(system: &str, name: &str) -> Result<Vec<PathBuf>> {
    let (system, processor) = system.split_once(' ').unwrap_or((system, ""));
    let system = if system == "Darwin" { "macos".to_owned() } else { system.to_lowercase() };
    let processor = match processor.to_lowercase().as_str() {
        "arm64" => "aarch64".to_owned(),
        "amd64" => "x86_64".to_owned(),
        other => other.to_owned(),
    };
    let folder = beside().unwrap_or_default();
    let is_ours = (system.as_str(), processor.as_str()) == (env::consts::OS, env::consts::ARCH);
    let folder = if is_ours { folder } else { folder.join(format!("{system}-{processor}")) };
    let programs = programs_in(&folder);
    if programs.is_empty() {
        return Err(Error::Setup(format!(
            "{name} runs {system} on {processor}, and there is no EveryTest for that here. Its programs belong in {}",
            folder.display()
        )));
    }
    Ok(programs)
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
