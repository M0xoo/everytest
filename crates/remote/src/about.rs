//! What there is to know about a machine before tests run on it.

use std::{
    env, fs,
    path::Path,
    time::{Duration, Instant},
};

use everytest_engine::{ENOUGH_ROOM, Error, Result, VERSION, node_version, room_in, session};
use futures_util::future::join_all;
use serde::{Deserialize, Serialize};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt},
    time::timeout,
};

use crate::{
    agent::{Act, logs},
    client::{Attempt, Trouble, agree_to_commands, way},
    launch::launch,
    machines::{self, Machine},
};

/// How long a machine may take to say all that, and for each answer after it.
const PATIENCE: Duration = Duration::from_secs(15);
/// How often it is asked for the time of an answer.
const ROUNDS: usize = 5;

#[derive(Debug, Serialize, Deserialize)]
pub struct About {
    system: String,
    version: String,
    node: Option<String>,
    /// How many bytes are free where projects go.
    room: Option<u64>,
    runs: Vec<Going>,
}

/// A run that goes on there.
#[derive(Debug, Serialize, Deserialize)]
struct Going {
    project: String,
    /// What `attach` takes.
    address: String,
    seconds: u64,
}

impl About {
    /// The machine this is called on.
    pub fn here() -> Self {
        let home = env::home_dir().unwrap_or_default();
        Self {
            system: format!("{} {}", env::consts::OS, env::consts::ARCH),
            version: VERSION.to_owned(),
            node: node_version(env::var("EVERYTEST_NODE").ok().as_deref()),
            room: room_in(&home),
            runs: going_on(&home.join("everytest")),
        }
    }
}

fn going_on(projects: &Path) -> Vec<Going> {
    let folders =
        |of: &Path| fs::read_dir(of).into_iter().flatten().flatten().map(|entry| entry.path()).filter(|path| path.is_dir());
    let mut all = Vec::new();
    for project in folders(projects) {
        let name = folders(&project).filter_map(|path| Some(path.file_name()?.to_string_lossy().into_owned()));
        let name = name.filter(|name| name != "runs").collect::<Vec<_>>().join(", ");
        for log in logs(&project.join("runs")).iter().filter(|log| session::is_going_on(log)) {
            let began = fs::metadata(session::mark(log)).and_then(|about| about.modified()).ok();
            let seconds = began.and_then(|began| began.elapsed().ok()).unwrap_or_default().as_secs();
            let [key, run] = [project.file_name(), log.file_stem()].map(|name| name.unwrap_or_default().to_string_lossy());
            all.push(Going { project: name.clone(), address: format!("{key}-{run}"), seconds });
        }
    }
    all
}

/// Prints what is known about each machine that `on` means, and answers whether all of them can be used.
pub async fn look(on: &str, directory: &Path) -> Result<bool> {
    let place = machines::find(on, directory)?;
    if let Some(file) = &place.file {
        agree_to_commands(&place.machines, file)?;
    }
    let asked = join_all(place.machines.iter().map(|machine| ask(machine, place.file.as_deref()))).await;
    let mut can_all = true;
    for (machine, asked) in place.machines.iter().zip(asked) {
        match asked {
            Ok((about, answer)) => print!("{}", shown(&machine.name, &about, answer)),
            Err(trouble) => {
                can_all = false;
                println!("  {}\n    ! {trouble}", machine.name);
            }
        }
    }
    Ok(can_all)
}

async fn ask(machine: &Machine, file: Option<&Path>) -> Attempt<(About, Duration)> {
    let say = |text: String| eprintln!("  {text}");
    let way = way(machine, file).await?;
    let mut agent = launch(&way, &machine.name, machine.is_windows, Act::About, &say).await?;
    let late = || Trouble::Final(Error::Setup(format!("it answers, but then says nothing for {} s", PATIENCE.as_secs())));
    let failed = |source| Trouble::Final(Error::Io { context: "the connection broke".to_owned(), source });
    let mut line = String::new();
    timeout(PATIENCE, agent.reader.read_line(&mut line)).await.map_err(|_| late())?.map_err(failed)?;
    let about = serde_json::from_str(&line).map_err(|_| Error::Setup("what it says about itself cannot be read".into()))?;
    let mut answers = Vec::new();
    for _ in 0..ROUNDS {
        let since = Instant::now();
        let round = async {
            agent.stream.writer.write_all(b"?").await?;
            agent.stream.writer.flush().await?;
            agent.reader.read_u8().await
        };
        timeout(PATIENCE, round).await.map_err(|_| late())?.map_err(failed)?;
        answers.push(since.elapsed());
    }
    answers.sort();
    Ok((about, answers[ROUNDS / 2]))
}

fn shown(name: &str, about: &About, answer: Duration) -> String {
    let runs = about.runs.iter().map(|run| match run.seconds / 60 {
        0 => format!("{}, for {} s ({})", run.project, run.seconds, run.address),
        minutes => format!("{}, for {minutes} min ({})", run.project, run.address),
    });
    let runs = runs.collect::<Vec<_>>().join("; ");
    let room = about.room.map_or_else(|| "not known".to_owned(), size);
    let little = about.room.and_then(too_little).map(|why| format!("    ! {why}\n")).unwrap_or_default();
    format!(
        "  {name}\n    Answers in  {:.1} ms\n    System      {}\n    EveryTest   {}\n    Node        {}\n    Free disk   {room}\n{little}    Running     {}\n",
        answer.as_secs_f64() * 1000.0,
        about.system,
        about.version,
        about.node.as_deref().unwrap_or("none that the login shell finds"),
        if runs.is_empty() { "nothing" } else { &runs },
    )
}

/// Why this much free disk is not enough.
pub fn too_little(room: u64) -> Option<String> {
    (room < ENOUGH_ROOM).then(|| format!("only {} are free there, and a few runs with pictures fill that", size(room)))
}

fn size(bytes: u64) -> String {
    if bytes < 1 << 30 { format!("{} MB", bytes >> 20) } else { format!("{} GB", bytes >> 30) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_what_to_know_first() {
        let going =
            |project: &str, address: &str, seconds| Going { project: project.to_owned(), address: address.to_owned(), seconds };
        let runs = vec![going("shop", "1a-2b", 200), going("blog", "3c-4d", 9)];
        let mut about =
            About { system: "linux x86_64".to_owned(), version: "1".to_owned(), node: None, room: Some(300 << 20), runs };
        let said = shown("box", &about, Duration::from_micros(23_400));
        for part in [
            "in  23.4 ms",
            "! only 300 MB are free",
            "shop, for 3 min (1a-2b); blog, for 9 s (3c-4d)",
            "none that the login shell finds",
        ] {
            assert!(said.contains(part), "{part} is not in:\n{said}");
        }
        (about.room, about.runs) = (Some(48 << 30), Vec::new());
        let said = shown("box", &about, Duration::from_millis(1));
        assert!(said.contains("48 GB\n    Running     nothing") && !said.contains('!'), "{said}");
    }
}
