//! What a plugin has to do that starts a machine for each run, or gives each a place of its own.

use std::{
    collections::HashSet,
    io,
    path::Path,
    process,
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

use everytest_protocol::{
    ErrorCode, Method, SessionId,
    connection::{DATA, Data, ENDED, PLACE, Ports, REACH, Reached, SAID, START, STAYS, Said, Start, Target, WRITE},
    from_json, program,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    process::Command,
    sync::mpsc,
    time::{Duration, Instant, sleep, timeout},
};

use super::{Checked, Checks, SOON};
use crate::{
    client::FROM,
    plugin::{Event, Plugin},
    stream::{Ends, LAST_WORDS, Way, open},
};

/// How long a machine may need until a program runs in it. The first one may have to be downloaded.
const PATIENCE: Duration = Duration::from_secs(600);
/// The last line of a program that did all it should. It goes on until its stdin ends.
const DONE: &str = "everytest-check-done";

type Answer<T> = std::result::Result<T, String>;

/// What the checks start, each time with a plugin of its own, as two runs do.
pub struct Rooms<'a> {
    pub program: &'a Path,
    pub name: &'a str,
    pub target: &'a Target,
}

struct Room {
    plugin: Arc<Plugin>,
    ends: Ends,
    session: SessionId,
    events: mpsc::UnboundedReceiver<Event>,
}

/// Why this computer cannot start one, if the plugin knows.
pub async fn can_start(way: &Way) -> Checked {
    let Way::Plugin { plugin, target, .. } = way else { return Ok(String::new()) };
    let (ends, ..) = open(plugin, target).await.map_err(|error| format!("`open` failed: {error}"))?;
    let why = ends.check().await;
    ends.close().await;
    why.map_or_else(|| Ok(String::new()), Err)
}

/// The checks of what makes it more than a way to a machine.
pub async fn examine(checks: &mut Checks, rooms: &Rooms<'_>, stays: bool, can_keep: bool) {
    if cfg!(windows) {
        println!("  ! Whether two are kept apart, and whether anything stays, is only checked on Linux and macOS");
        return;
    }
    let mark = format!("{:x}", SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos());
    // The same folder that the files of a project would be in.
    let folder = format!("\"$HOME/everytest/check-{mark}${{{PLACE}:+-${PLACE}}}\"");
    checks.tell("lets EveryTest write to its folder in /tmp", writes(rooms).await);
    checks.tell("keeps two at once apart", apart(rooms, &folder).await);
    if stays {
        checks.tell("has the same files the next time", again(rooms, &folder).await);
    } else {
        checks.tell("begins as new each time", anew(rooms, &folder).await);
        if can_keep {
            checks.tell("refuses to begin as one that it never kept", never_kept(rooms, &mark).await);
            checks.tell("goes on from what it kept, and changes do not come back", kept(rooms, &folder, &mark).await);
        }
    }
    checks.tell("leads to services with `reach`", reaches(rooms, &mark).await);
    checks.tell("leaves nothing running after `close`", leaves(rooms, stays, false).await);
    checks.tell("leaves nothing running when it is killed", leaves(rooms, stays, true).await);
    if stays {
        let _ = rooms.run(&format!("rm -rf \"$HOME/everytest/check-{mark}\"*")).await;
    }
}

/// The sockets of sessions are there, as their paths have to be short.
async fn writes(rooms: &Rooms<'_>) -> Checked {
    // No `mkdir -p`: it also looks at `/tmp`, which may be closed.
    let script = "folder=/tmp/everytest-sessions-$(id -u); mkdir -m 700 $folder 2>/dev/null; mkdir $folder/check-$$ && \
                  rmdir $folder/check-$$";
    let (room, seen) = rooms.start(None, &format!("({script}) 2>&1 || true")).await?;
    room.close().await?;
    if seen.trim().is_empty() { Ok(String::new()) } else { Err(format!("EveryTest cannot start there: {}", seen.trim())) }
}

async fn apart(rooms: &Rooms<'_>, folder: &str) -> Checked {
    let (first, _) = rooms.start(None, &format!("mkdir -p {folder} && echo first > {folder}/first")).await?;
    let (second, seen) = rooms.start(None, &format!("mkdir -p {folder} && ls {folder}")).await?;
    second.close().await?;
    first.close().await?;
    if seen.contains("first") { Err("the second one had a file that the first one wrote".into()) } else { Ok(String::new()) }
}

async fn again(rooms: &Rooms<'_>, folder: &str) -> Checked {
    rooms.run(&format!("mkdir -p {folder} && echo here > {folder}/again")).await?;
    let seen = rooms.run(&format!("cat {folder}/again")).await?;
    let is_there = seen.contains("here");
    is_there.then(String::new).ok_or_else(|| format!("its `kinds` have \"{STAYS}\", and a file was gone the next time"))
}

async fn anew(rooms: &Rooms<'_>, folder: &str) -> Checked {
    rooms.run(&format!("mkdir -p {folder} && echo old > {folder}/old")).await?;
    let seen = rooms.run(&format!("ls {folder} || true")).await?;
    if seen.contains("old") { Err("a file of the one before was still there".into()) } else { Ok(String::new()) }
}

/// Says where the home is.
const HOME: &str = "(cd && pwd -P)";

/// Only after `invalid` is the setup done. Whatever starts without a word has none.
async fn never_kept(rooms: &Rooms<'_>, mark: &str) -> Checked {
    let plugin = Arc::new(Plugin::start(rooms.program, rooms.name).await.map_err(|error| error.to_string())?);
    let mut target = rooms.target.clone();
    target.options.insert(FROM.to_owned(), format!("never-{mark}").into());
    let refused = async {
        let (_ends, session, _events) = open(&plugin, &target).await?;
        let start = Start { command: "exit 0".to_owned(), here: Vec::new() };
        plugin.ask(Method::Call, Some(session), Some(START), &start).await
    };
    match timeout(PATIENCE, refused).await {
        Ok(Err(error)) if error.code == ErrorCode::Invalid => Ok(String::new()),
        Ok(Err(error)) => Err(format!("it needs the code `invalid`, and not {:?}: {error}", error.code)),
        Ok(Ok(_)) => Err(format!("it started one, though it has nothing with the name in `{FROM}`")),
        Err(_) => Err(format!("it did not answer within {} s", PATIENCE.as_secs())),
    }
}

async fn kept(rooms: &Rooms<'_>, folder: &str, mark: &str) -> Checked {
    let name = format!("check-{mark}");
    let setup = format!("mkdir -p {folder} && echo setup > {folder}/kept && {HOME}");
    let (room, home) = rooms.start(None, &setup).await?;
    let can_keep = room.ends.keep(&name).await.map_err(|error| format!("`keep` failed: {error}"))?;
    room.close().await?;
    if !can_keep {
        return Ok("it has no `keep`, so every run does the setup".into());
    }
    let mut now = String::new();
    for _ in 0..2 {
        let look = format!("{HOME}; mkdir -p {folder}; cat {folder}/kept 2>&1; echo changed > {folder}/kept");
        let (room, seen) = rooms.start(Some(&name), &look).await?;
        room.close().await?;
        if seen.contains("changed") {
            return Err("one had what another one changed after `keep`".into());
        }
        if !seen.contains("setup") {
            return Err(format!("with `{FROM}`, a file from before `keep` was not there"));
        }
        now = seen.lines().next().unwrap_or_default().to_owned();
    }
    let was = home.trim_end();
    if now != was {
        return Err(format!("its home was {was} and is {now} now, so the setup runs again each time"));
    }
    Ok(String::new())
}

/// Asks the address in `$place` for a page, with what the machine has for it.
const ASK: &str = r#"read -r place; host=${place%:*} port=${place##*:}
if command -v curl; then curl -s -m 5 --noproxy '*' "http://$place/"
elif command -v wget; then http_proxy= wget -q -T 5 -O - "http://$place/"
elif command -v bash; then bash -c 'exec 3<>"/dev/tcp/$1/$2" && printf "GET / HTTP/1.0\r\n\r\n" >&3 && cat <&3' sh "$host" "$port"
elif command -v nc; then printf 'GET / HTTP/1.0\r\n\r\n' | nc -w 5 "$host" "$port"
else echo no-program
fi 2>&1 || true"#;

/// A run does without a wrong answer and says nothing about it.
async fn reaches(rooms: &Rooms<'_>, mark: &str) -> Checked {
    let failed = |error: io::Error| format!("cannot listen on this computer: {error}");
    let service = TcpListener::bind("127.0.0.1:0").await.map_err(failed)?;
    let port = service.local_addr().map_err(failed)?.port();
    let answers = async {
        loop {
            let Ok((mut socket, _)) = service.accept().await else { continue };
            let _ = timeout(Duration::from_secs(1), socket.read(&mut [0; 1024])).await;
            let _ = socket.write_all(format!("HTTP/1.0 200 OK\r\nContent-Length: {}\r\n\r\n{mark}", mark.len()).as_bytes()).await;
        }
    };
    tokio::select! {
        checked = leads_to(rooms, port, mark) => checked,
        () = answers => Ok(String::new()),
    }
}

async fn leads_to(rooms: &Rooms<'_>, port: u16, mark: &str) -> Checked {
    let (mut room, _) = rooms.start(None, &format!("echo {DONE}; {ASK}")).await?;
    let ports = Ports { ports: vec![port] };
    let asked = room.plugin.ask(Method::Call, Some(room.session), Some(REACH), &ports);
    let answer = match timeout(LAST_WORDS, asked).await {
        Ok(Ok(answer)) => answer,
        Ok(Err(error)) if error.code == ErrorCode::Unsupported => {
            room.close().await?;
            return Ok("it has no `reach`, so EveryTest passes on all that tests say to services".into());
        }
        Ok(Err(error)) => return Err(format!("`reach` failed: {error}")),
        Err(_) => return Err(format!("`reach` was not answered within {} s", LAST_WORDS.as_secs())),
    };
    let Reached { places } = from_json(answer.as_deref()).map_err(|error| format!("`reach` was answered wrongly: {error}"))?;
    if let Some(other) = places.keys().find(|other| **other != port) {
        return Err(format!("`reach` was asked for port {port} and answered for {other}"));
    }
    let Some(place) = places.get(&port) else {
        room.close().await?;
        return Ok("it knows no way to the port of this check, so whether its places are right was not seen".into());
    };
    let data = Data { data: format!("{place}\n").into_bytes() };
    let written = room.plugin.ask(Method::Call, Some(room.session), Some(WRITE), &data).await;
    written.map_err(|error| format!("`write` failed: {error}"))?;
    let seen = timeout(PATIENCE, room.hears("asking that place")).await;
    let seen = seen.unwrap_or_else(|_| Err(format!("a program did not end within {} s", PATIENCE.as_secs())))?;
    room.close().await?;
    if seen.contains(mark) {
        Ok(String::new())
    } else if seen.contains("no-program") {
        Ok(format!("whether {place} is right was not seen, as the machine has no curl, wget, bash or nc"))
    } else {
        Err(format!("for port {port} it gave the place {place}, and in the machine that does not lead to what listens there"))
    }
}

/// Looks from outside, at the processes of this computer. Only where nothing stays, a program must not leave another one behind.
async fn leaves(rooms: &Rooms<'_>, stays: bool, is_killed: bool) -> Checked {
    let before = descendants().await?;
    let (room, _) = rooms.start(None, if stays { "true" } else { "sleep 3600 & true" }).await?;
    let started: HashSet<u32> = descendants().await?.difference(&before).copied().collect();
    if is_killed {
        room.plugin.kill();
    } else {
        room.close().await?;
    }
    let until = Instant::now() + SOON * 2;
    loop {
        let all = processes().await?;
        let left: Vec<_> = all
            .iter()
            .filter(|process| started.contains(&process.id))
            .map(|process| format!("{} ({})", process.command, process.id))
            .collect();
        if left.is_empty() {
            return Ok(String::new());
        }
        if Instant::now() > until {
            return Err(format!("still running {} s later: {}", (SOON * 2).as_secs(), left.join(", ")));
        }
        sleep(Duration::from_millis(200)).await;
    }
}

impl Rooms<'_> {
    /// Does `script` in a new one, and answers what it printed. It is over then.
    async fn run(&self, script: &str) -> Answer<String> {
        let (room, seen) = self.start(None, script).await?;
        room.close().await?;
        Ok(seen)
    }

    /// The same, and it goes on.
    async fn start(&self, from: Option<&str>, script: &str) -> Answer<(Room, String)> {
        let plugin = Arc::new(Plugin::start(self.program, self.name).await.map_err(|error| error.to_string())?);
        let mut target = self.target.clone();
        target.options.extend(from.map(|from| (FROM.to_owned(), from.into())));
        let opened = open(&plugin, &target).await.map_err(|error| format!("`open` failed: {error}"))?;
        let (ends, session, events) = opened;
        let mut room = Room { plugin, ends, session, events };
        let seen = timeout(PATIENCE, room.does(script)).await;
        let seen = seen.unwrap_or_else(|_| Err(format!("a program did not end within {} s", PATIENCE.as_secs())))?;
        Ok((room, seen))
    }
}

impl Room {
    async fn does(&mut self, script: &str) -> Answer<String> {
        let start = Start { command: format!("{{ {script}; }} && echo {DONE} && cat"), here: Vec::new() };
        let started = self.plugin.ask(Method::Call, Some(self.session), Some(START), &start).await;
        started.map_err(|error| format!("`start` failed: {error}"))?;
        self.hears(script).await
    }

    /// What it prints until `script` is done.
    async fn hears(&mut self, script: &str) -> Answer<String> {
        let (mut seen, mut said) = (Vec::new(), String::new());
        while let Some((event, data)) = self.events.recv().await {
            let wrong = |error: everytest_protocol::PluginError| error.to_string();
            match event.as_str() {
                DATA => seen.extend(from_json::<Data>(data.as_deref()).map_err(wrong)?.data),
                SAID => said += &from_json::<Said>(data.as_deref()).map_err(wrong)?.text,
                ENDED => return Err(format!("`{script}` failed: {said}")),
                _ => {}
            }
            if let Some(seen) = String::from_utf8_lossy(&seen).split_once(DONE).map(|(seen, _)| seen.to_owned()) {
                return Ok(seen);
            }
        }
        Err("the plugin stopped".into())
    }

    async fn close(self) -> Answer<()> {
        let closed = timeout(SOON, self.plugin.ask(Method::Close, Some(self.session), None, &())).await;
        closed.map_err(|_| "`close` was not answered".to_owned())?.map_err(|error| format!("`close` failed: {error}"))?;
        Ok(())
    }
}

struct Process {
    id: u32,
    parent: u32,
    command: String,
}

async fn processes() -> Answer<Vec<Process>> {
    let listed = program::output(Command::new("ps").args(["-axo", "pid=,ppid=,stat=,comm="])).await;
    let listed = listed.map_err(|error| format!("cannot list the processes: {error}"))?;
    let read = |line: &str| {
        let mut parts = line.split_whitespace();
        let (id, parent, state) = (parts.next()?.parse().ok()?, parts.next()?.parse().ok()?, parts.next()?);
        // One that has ended is listed until its parent asks.
        (!state.starts_with('Z')).then(|| Process { id, parent, command: parts.collect::<Vec<_>>().join(" ") })
    };
    Ok(String::from_utf8_lossy(&listed.stdout).lines().filter_map(read).collect())
}

/// All that this process started, and what that started.
async fn descendants() -> Answer<HashSet<u32>> {
    let all = processes().await?;
    let mut found = HashSet::from([process::id()]);
    loop {
        let more: Vec<_> = all.iter().filter(|one| found.contains(&one.parent) && !found.contains(&one.id)).collect();
        if more.is_empty() {
            return Ok(found);
        }
        found.extend(more.iter().map(|one| one.id));
    }
}
