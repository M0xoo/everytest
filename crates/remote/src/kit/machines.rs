//! What a plugin has to do that gives machines to a server.

use std::{
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

use everytest_engine::Result;
use everytest_protocol::{
    ErrorCode, Method, PluginError, SessionId,
    connection::Target,
    from_json,
    machines::{Find, LIST, List, OFFER, Offer, REACH, Reach, START, STOP, Start, Started, Stop, Stopped, Wants},
};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::Map;
use tokio::time::{Duration, Instant, sleep, timeout, timeout_at};

use super::{Checked, Checks, KIND, close, door::Door, later, open, options_of, stranger, ways};
use crate::plugin::{Plugin, locate};

type Answer<T> = std::result::Result<T, String>;

/// How long a machine may need until it is on, or off.
const PATIENCE: Duration = Duration::from_secs(300);
/// How long the server waits for an answer.
const ANSWERS: Duration = Duration::from_secs(60);
/// How long the machine is asked for that all checks use, and the one that nobody stops.
const LONG: u32 = 900;
const SHORT: u32 = 20;
/// How much later that one may end.
const LATE: Duration = Duration::from_secs(40);
/// Our way to a machine that a server has.
const OURS: &str = "cloud";
/// Nobody has a machine with this label.
const NOWHERE: &str = "everytest-plugin-check-nowhere";

struct Place<'a> {
    plugin: &'a Plugin,
    session: SessionId,
    owner: &'a str,
}

/// Sees whether a server can get machines from a plugin, and answers whether it can.
pub async fn examine(program: &Path, name: &str, target: &Target) -> Result<bool> {
    let plugin = Plugin::start(program, name).await?;
    let mut checks = Checks { are_fine: true };
    checks.tell("says which options it has", options_of(&plugin.manifest));
    let is_way = plugin.manifest.kinds.iter().any(|kind| kind == KIND);
    checks.tell("refuses an action it does not know", stranger(&plugin, target).await);
    checks.tell("works with an EveryTest that came later", later(&plugin).await);
    let session = match open(&plugin, target).await {
        Ok(session) => session,
        Err(problem) => {
            checks.tell("opens", Err(problem));
            return Ok(false);
        }
    };
    let since = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
    let owner = format!("check{since:x}");
    let place = Place { plugin: &plugin, session, owner: &owner };
    let (first, second) = (format!("{owner}a"), format!("{owner}b"));
    let offer = place.offer().await;
    if let Ok(offer) = &offer {
        let paid = |seconds: u32| offer.start + offer.minute * f64::from(seconds.max(offer.least)) / 60.0;
        let cost = paid(LONG) + paid(SHORT);
        if cost > 0.0 {
            println!("  ! This starts two machines, which cost ${cost:.2} at most");
        }
    }
    checks.tell("says what a machine has and costs", offer.map(|_| String::new()));
    checks.tell("refuses a wish that it cannot meet", place.refuses(&format!("{owner}c")).await);
    let started = place.start(&first, LONG).await;
    let is_on = started.is_ok();
    checks.tell("starts a machine", started);
    if is_on {
        checks.tell("has a way to its machines", place.way(&first, is_way).await);
        let short = place.start(&second, SHORT).await;
        let began = Instant::now();
        checks.tell("starts it once, however often it is asked", place.once(&first).await);
        checks.tell("keeps the machines of two servers apart", place.apart(&first).await);
        // Whatever goes wrong here, the machines are stopped below.
        if is_way {
            let mut options = target.options.clone();
            options.insert("machine".into(), first.clone().into());
            println!("  On the machine:");
            on_it(&mut checks, program, name, Target { directory: target.directory.clone(), options }).await;
        }
        let is_open = matches!(place.reach(&first).await, Ok(Some(_)));
        if is_open {
            println!("  On the machine, at the address of `{REACH}`:");
            place.straight(&mut checks, &first, &target.directory).await;
        }
        if is_way || is_open {
            println!("  And then:");
        }
        checks.tell("still knows it after it was started again", known(program, name, target, &owner, &first).await);
        let alone = match short {
            Ok(_) => place.ends(&second, began).await,
            Err(problem) => Err(problem),
        };
        checks.tell("ends a machine whose time is over, though nobody asks", alone);
    }
    // Also what could not be started, or was given for a wish that nobody can meet, may be on.
    let stopped = place.stop(&first).await;
    if is_on {
        checks.tell("stops a machine, and says nothing of one that is gone", stopped);
    }
    for name in [second, format!("{owner}c")] {
        let _ = place.stop(&name).await;
    }
    if is_on {
        let alone = place.reach(&first).await;
        let is_gone = match alone {
            Ok(Some(_)) => Err(format!("`{REACH}` still says how to get to it")),
            Ok(None) | Err(_) if is_way => gone(&plugin, target, &first).await,
            Ok(None) | Err(_) => Ok(String::new()),
        };
        checks.tell("has no way to a machine that is gone", is_gone);
    }
    checks.tell("closes", close(&plugin, session).await);
    let ended = plugin.hang_up(super::SOON).await;
    checks.tell("ends when its stdin does", ended.then(String::new).ok_or_else(|| "it still runs after 10 s".to_owned()));
    Ok(checks.are_fine)
}

/// What goes over the way that `plugin` has to a machine.
async fn on_it(checks: &mut Checks, program: &Path, plugin: &str, target: Target) {
    let done = match Plugin::start(program, plugin).await {
        Ok(way) => ways(way, program, plugin, target).await,
        Err(error) => Err(error),
    };
    match done {
        Ok(are_fine) => checks.are_fine &= are_fine,
        Err(error) => checks.tell("opens a way to the machine", Err(error.to_string())),
    }
}

async fn known(program: &Path, plugin: &str, target: &Target, owner: &str, name: &str) -> Checked {
    let plugin = Plugin::start(program, plugin).await.map_err(|error| error.to_string())?;
    let place = Place { plugin: &plugin, session: open(&plugin, target).await?, owner };
    let names = place.list().await?;
    plugin.hang_up(super::SOON).await;
    names.iter().any(|on| on == name).then(String::new).ok_or_else(|| "it does not list the machine any more".into())
}

/// Its program must not run anywhere else instead.
async fn gone(plugin: &Plugin, target: &Target, name: &str) -> Checked {
    use everytest_protocol::connection::{ENDED, Ended, START, Start};
    let mut options: Map<_, _> = target.options.clone();
    options.insert("machine".into(), name.into());
    let target = Target { directory: target.directory.clone(), options };
    let opened = timeout(PATIENCE, plugin.open(&target)).await.map_err(|_| "`open` was not answered")?;
    let Ok((session, mut events)) = opened else { return Ok(String::new()) };
    let command = Start { command: "exit 0".into(), here: Vec::new() };
    let begun = timeout(PATIENCE, plugin.ask(Method::Call, Some(session), Some(START), &command)).await;
    let ran = async {
        while let Some((event, data)) = events.recv().await {
            if event == ENDED {
                return from_json::<Ended>(data.as_deref()).is_ok_and(|ended| ended.code == Some(0));
            }
        }
        false
    };
    let has_run = matches!(begun, Ok(Ok(_))) && timeout(PATIENCE, ran).await.unwrap_or(false);
    plugin.tell(Method::Close, session);
    if has_run { Err("a program ran, though its machine was stopped".into()) } else { Ok(String::new()) }
}

impl Place<'_> {
    async fn call(&self, action: &str, params: &impl Serialize) -> Answer<std::result::Result<Box<str>, PluginError>> {
        let asked = timeout(ANSWERS, self.plugin.ask(Method::Call, Some(self.session), Some(action), params)).await;
        let answer = asked.map_err(|_| format!("`{action}` was not answered within a minute"))?;
        Ok(answer.map(|answer| answer.map_or_else(|| "null".into(), |answer| answer.get().into())))
    }

    async fn ask<T: DeserializeOwned>(&self, action: &str, params: &impl Serialize) -> Answer<T> {
        let answer = self.call(action, params).await?.map_err(|error| format!("`{action}` failed: {error}"))?;
        serde_json::from_str(&answer).map_err(|error| format!("`{action}` was answered with {answer}: {error}"))
    }

    async fn offer(&self) -> Answer<Offer> {
        let offer: Offer = self.ask(OFFER, &()).await?;
        if offer.processors == 0 || offer.memory == 0 {
            return Err("a machine has at least one of the `processors` and 1 GB of `memory`".into());
        }
        if [offer.start, offer.minute].iter().any(|price| *price < 0.0) {
            return Err("`start` and `minute` are prices, and cannot be below 0".into());
        }
        Ok(offer)
    }

    async fn list(&self) -> Answer<Vec<String>> {
        self.ask(LIST, &List { owner: self.owner.into() }).await
    }

    async fn refuses(&self, name: &str) -> Checked {
        let wants = Wants { labels: vec![NOWHERE.into()], ..Wants::default() };
        match self.call(START, &Start { owner: self.owner.into(), name: name.into(), seconds: SHORT, wants }).await? {
            Err(error) if matches!(error.code, ErrorCode::Invalid | ErrorCode::Unsupported) => Ok(String::new()),
            Err(error) => Err(format!(
                "a label that no machine has was answered with the code {:?}, so a server tries again. It has to be `invalid` or \
                 `unsupported`: {error}",
                error.code
            )),
            Ok(_) => Err("a machine was started for a label that none has, and nobody was told".into()),
        }
    }

    async fn start(&self, name: &str, seconds: u32) -> Checked {
        let began = Instant::now();
        let is_on = async {
            loop {
                let start = Start { owner: self.owner.into(), name: name.into(), seconds, wants: Wants::default() };
                if self.ask::<Started>(START, &start).await?.is_on {
                    return Ok::<_, String>(());
                }
                sleep(Duration::from_secs(1)).await;
            }
        };
        timeout(PATIENCE, is_on).await.map_err(|_| format!("it was not on after {} minutes", PATIENCE.as_secs() / 60))??;
        Ok(format!("{:.1} s", began.elapsed().as_secs_f64()))
    }

    /// How to get to a machine without the server, if the plugin has a way for that.
    async fn reach(&self, name: &str) -> Answer<Option<Reach>> {
        match self.call(REACH, &Find { owner: self.owner.into(), name: name.into() }).await? {
            Err(error) if error.code == ErrorCode::Unsupported => Ok(None),
            Err(error) => Err(format!("`{REACH}` failed: {error}")),
            Ok(answer) => serde_json::from_str(&answer)
                .map(Some)
                .map_err(|error| format!("`{REACH}` was answered with something else than a `url` and `headers`: {error}")),
        }
    }

    async fn way(&self, name: &str, is_way: bool) -> Checked {
        match self.reach(name).await? {
            Some(Reach { url, .. })
                if ["https://", "http://127.0.0.1:", "http://localhost:"].iter().any(|safe| url.starts_with(safe)) =>
            {
                Ok("without the server".into())
            }
            Some(_) => Err(format!("the `url` of `{REACH}` has to begin with https://, or everyone on the way can read along")),
            None if is_way => Ok("through the server".into()),
            None => Err(format!("it needs an answer to `{REACH}`, or \"connection\" among its `kinds`")),
        }
    }

    /// Gets to the machine as whoever began a run does: with our own way, which asks a server for the address.
    async fn straight(&self, checks: &mut Checks, name: &str, directory: &Path) {
        let opened = async {
            let program = locate(OURS, directory).ok_or_else(|| format!("there is no plugin \"{OURS}\""))?;
            let door = Door::open().await.map_err(|error| error.to_string())?;
            let options = door.options().map_err(|error| error.to_string())?;
            Ok::<_, String>((program, door, options))
        };
        let (program, door, options) = match opened.await {
            Ok(opened) => opened,
            Err(problem) => return checks.tell("opens a way to the machine", Err(problem)),
        };
        let target = Target { directory: directory.to_owned(), options };
        tokio::select! {
            () = on_it(checks, &program, OURS, target) => {}
            () = door.answer(async || self.reach(name).await) => {}
        }
    }

    async fn once(&self, name: &str) -> Checked {
        self.start(name, LONG).await?;
        match self.list().await?.iter().filter(|on| *on == name).count() {
            1 => Ok(String::new()),
            0 => Err(format!("`{LIST}` does not have the machine that is on")),
            many => Err(format!("{many} machines have the same name")),
        }
    }

    async fn apart(&self, name: &str) -> Checked {
        let other = format!("{}x", self.owner);
        let other = Place { owner: &other, ..*self };
        if !other.list().await?.is_empty() {
            return Err("another server was told of the machine".into());
        }
        // It may refuse that, or say that there is none.
        let _ = other.call(STOP, &Stop { owner: other.owner.into(), name: name.into() }).await?;
        let is_there = self.list().await?.iter().any(|on| on == name);
        is_there.then(String::new).ok_or_else(|| "another server could stop the machine".into())
    }

    async fn is_off(&self, name: &str, end: Instant) -> Answer<bool> {
        loop {
            if !self.list().await?.iter().any(|on| on == name) {
                return Ok(true);
            }
            if Instant::now() >= end {
                return Ok(false);
            }
            sleep(Duration::from_secs(1)).await;
        }
    }

    async fn ends(&self, name: &str, began: Instant) -> Checked {
        let end = began + Duration::from_secs(SHORT.into()) + LATE;
        let is_off = timeout_at(end + LATE, self.is_off(name, end)).await.map_err(|_| format!("`{LIST}` was not answered"))??;
        let late = || format!("it was started for {SHORT} s, and still on {} s after them", LATE.as_secs());
        is_off.then(String::new).ok_or_else(late)
    }

    async fn stop(&self, name: &str) -> Checked {
        let stop = Stop { owner: self.owner.into(), name: name.into() };
        let _: Stopped = self.ask(STOP, &stop).await?;
        if !self.is_off(name, Instant::now() + PATIENCE).await? {
            return Err(format!("it was still on {} minutes after `{STOP}`", PATIENCE.as_secs() / 60));
        }
        let _: Stopped = self.ask(STOP, &stop).await.map_err(|problem| format!("asked again, {problem}"))?;
        Ok(String::new())
    }
}
