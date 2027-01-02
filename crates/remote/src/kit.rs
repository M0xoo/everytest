//! For those who write a plugin: an example to start from, and what it has to be able to do.

mod agent;
mod browser;
mod ci;
mod door;
mod fixture;
mod format;
mod machines;
mod publisher;
mod report;
mod sandbox;
mod secrets;
mod sign_in;
mod storage;
mod studio;

use std::{
    env, fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};

use everytest_engine::{Error, Options, Output, Result, cache};
use everytest_protocol::{
    ErrorCode, Hello, Manifest, Method, PROTOCOL_VERSION, SessionId,
    connection::{ENDED, Ended, KIND, SAID, SANDBOX, START, STAYS, Said, Start, Target},
    files::FETCH,
    from_json,
    machines::{KIND as MACHINES, OFFER},
    storage::READ,
};
use serde::Serialize;
use serde_json::{Map, Value, json};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    time::{Instant, sleep, timeout},
};

use self::door::Door;
use crate::{
    agent::Act,
    client::{self, Ending},
    launch::{Agent, launch},
    machines::{Connection, Machine},
    plugin::{Plugin, locate},
    stream::{Way, is},
};

/// How long anything small may take.
const SOON: Duration = Duration::from_secs(10);
/// Lines the run of the last check prints, and after which of them its connection breaks.
const LINES: usize = 30;
const BREAKS: [usize; 3] = [3, 10, 20];

/// All that somebody can write a plugin for.
const KINDS: [&str; 15] = [
    fixture::KIND,
    format::KIND,
    report::KIND,
    secrets::KIND,
    KIND,
    storage::KIND,
    storage::FILES,
    sign_in::KIND,
    ci::KIND,
    studio::KIND,
    agent::KIND,
    publisher::KIND,
    MACHINES,
    SANDBOX,
    browser::KIND,
];

/// Writes a plugin that works, for someone to change.
pub fn create(kind: &str, file: &Path) -> Result<()> {
    let example = match kind {
        KIND => include_str!("connection.mjs"),
        report::KIND => include_str!("report.mjs"),
        fixture::KIND => include_str!("fixture.mjs"),
        secrets::KIND => include_str!("secrets.mjs"),
        format::KIND => include_str!("format.mjs"),
        storage::KIND => include_str!("storage.mjs"),
        storage::FILES => include_str!("files.mjs"),
        sign_in::KIND => include_str!("sign_in.mjs"),
        ci::KIND => include_str!("ci.mjs"),
        studio::KIND => include_str!("studio.mjs"),
        agent::KIND => include_str!("agent.mjs"),
        publisher::KIND => include_str!("publisher.mjs"),
        MACHINES => include_str!("machines.mjs"),
        SANDBOX => include_str!("sandbox.mjs"),
        browser::KIND => include_str!("browser.mjs"),
        _ => {
            return Err(Error::Setup(format!("there is no example of \"{kind}\", only of {}", KINDS.join(", "))));
        }
    };
    let file = if file.extension().is_some() { file.to_owned() } else { file.with_extension("mjs") };
    if file.extension().is_none_or(|extension| extension != "mjs" && extension != "js") {
        return Err(Error::Setup(format!("the example is in JavaScript, so {} has to end in .mjs", file.display())));
    }
    if file.exists() {
        return Err(Error::Setup(format!("{} is there already", file.display())));
    }
    let name = file.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let written =
        file.parent().map_or(Ok(()), fs::create_dir_all).and_then(|()| fs::write(&file, example.replace("NAME", &name)));
    written.map_err(|source| Error::Io { context: format!("cannot write {}", file.display()), source })?;
    let shown = if file.is_absolute() || file.starts_with(".") { file.clone() } else { Path::new(".").join(&file) };
    // With `/` on Windows too: in the config, `\t` would be a tab.
    let shown = shown.display().to_string().replace(std::path::MAIN_SEPARATOR, "/");
    if kind == fixture::KIND {
        println!(
            "  {shown} lets tests write and read the files of a folder. Change `actions` in it, and see whether it still works:\n"
        );
        println!("    everytest plugin check {shown}\n\n  Then name it in the config:\n");
        println!("    plugins: {{ {name}: '{shown}' }},\n\n  A test has it as a fixture then:\n");
        println!("    test('writes', async ({{ {name} }}) => {{");
        println!("      await {name}.write('a.txt', 'hello');\n      await expect({name}).toHaveFile('a.txt');\n    }});");
        return Ok(());
    }
    if kind == format::KIND {
        println!(
            "  {shown} makes a test of each line like `2 + 3 = 5` in files that end in .cases. Change `written` in it, and see"
        );
        println!("  whether it still works, with a file of yours:\n");
        println!("    everytest plugin check {shown} -- sums.cases\n\n  Then name it in the config:\n");
        println!("    formats: ['{shown}'],");
        return Ok(());
    }
    if kind == secrets::KIND {
        println!("  {shown} knows the secrets in a file. Change `value` in it, and see whether it still works:\n");
        println!("    everytest plugin check {shown} file=secrets.json\n\n  Then name it in the config:\n");
        println!("    secrets: {{ plugin: '{shown}', file: 'secrets.json' }},\n");
        println!("  The options of other plugins can say {{ secret: 'NAME' }} then.");
        return Ok(());
    }
    if kind == storage::KIND {
        println!(
            "  {shown} keeps what a server knows in a JSON file. Change `read` and `keep` in it, and see whether it still works:\n"
        );
        println!("    everytest plugin check {shown} file=check.json\n\n  Then name it in server.yml:\n");
        println!("    storage: {{ plugin: {shown}, file: everytest.json }}");
        return Ok(());
    }
    if kind == storage::FILES {
        println!(
            "  {shown} keeps the pictures of a server in a folder. Change `keep`, `fetch` and `drop` in it, and see whether it \
             still works:\n"
        );
        println!("    everytest plugin check {shown} folder=check\n\n  Then name it in server.yml:\n");
        println!("    files: {{ plugin: {shown}, folder: files }}");
        return Ok(());
    }
    if kind == sign_in::KIND {
        println!(
            "  {shown} signs people in with a page of your own. Change `begin` and `finish` in it, and see whether it still works:\n"
        );
        println!("    everytest plugin check {shown} page=https://acme.com/sign-in key=anything\n");
        println!("  Then name it in server.yml:\n\n    sign-in:");
        println!("      acme: {{ plugin: {shown}, page: https://acme.com/sign-in, key: {{ secret: SIGN_IN_KEY }} }}");
        return Ok(());
    }
    if kind == ci::KIND {
        println!(
            "  {shown} knows the jobs of a CI service that signs its tokens with a key. Change `check` in it, and see whether it \
             still refuses what it has to:\n"
        );
        println!("    everytest plugin check {shown} key=anything\n\n  Then name it in server.yml:\n");
        println!("    ci:\n      acme: {{ plugin: {shown}, key: {{ secret: CI_KEY }} }}");
        return Ok(());
    }
    if kind == studio::KIND {
        println!(
            "  {shown} adds a page to Studio with the tickets of a JSON file, and a button that makes one for a failure. Change \
             `pages`, `about` and `buttons` in it, and see whether it still works:\n"
        );
        println!("    everytest plugin check {shown} file=tickets.json\n\n  Then name it in the config:\n");
        println!("    studio: [{{ plugin: '{shown}', file: 'tickets.json' }}],");
        return Ok(());
    }
    if kind == publisher::KIND {
        println!(
            "  {shown} shows people a repair: it writes each to a file in a folder. Change `propose` in it, and see whether it still works:\n"
        );
        println!("    everytest plugin check {shown} to=repairs\n\n  Then have it propose one:\n");
        println!("    everytest fix --agent command --option run='your-agent' --propose {shown} --propose-option to=repairs");
        return Ok(());
    }
    if kind == agent::KIND {
        println!(
            "  {shown} is an agent: a command that reads its task from stdin. Change `work` in it, and see whether it still works:\n"
        );
        println!("    everytest plugin check {shown} run='your-agent'\n\n  Then have it repair a test that failed:\n");
        println!("    everytest fix --agent {shown} --option run='your-agent'");
        return Ok(());
    }
    if kind == MACHINES {
        println!(
            "  {shown} pretends that folders of this computer are machines. Change `start`, `stop`, `list` and `connect` in it, \
             and see whether it still works:\n"
        );
        println!("    everytest plugin check {shown} folder=check\n\n  Then name it in server.yml:\n");
        println!("    machines: {{ plugin: {shown}, folder: machines }}");
        return Ok(());
    }
    if kind == SANDBOX {
        println!(
            "  {shown} pretends that folders of this computer are machines, so it protects nothing yet. Change `create`, \
             `connect`, `keep` and `remove` in it, and see whether it still works:\n"
        );
        println!("    everytest plugin check {shown} folder=check\n\n  Then name it in everytest.yml:\n");
        println!("    sandbox:\n      machine: {{ plugin: {shown} }}");
        return Ok(());
    }
    if kind == browser::KIND {
        println!(
            "  {shown} leaves the work to our browser, and sees all that goes past. Change `actions` and `answered` in it, and see \
             whether it still works:\n"
        );
        println!("    everytest plugin check {shown}\n\n  Then name it in the config:\n");
        println!("    plugins: {{ chromium: '{shown}' }},");
        return Ok(());
    }
    if kind == report::KIND {
        println!(
            "  {shown} is a report that writes a list in Markdown. Change `written` in it, and see whether it still works:\n"
        );
        println!("    everytest plugin check {shown}\n\n  Then name it in the config:\n");
        println!("    reporter: ['list', {{ plugin: '{shown}', file: 'results.md' }}],");
        return Ok(());
    }
    println!(
        "  {shown} is a connection to this very computer. Change `connect` in it, and see whether it still does all it has to:\n"
    );
    println!("    everytest plugin check {shown} host=build-box\n\n  Then name it in machines.yml:\n");
    println!("    {name}:\n      connection: {{ plugin: {shown}, host: build-box }}");
    Ok(())
}

/// The kinds that have checks, in their order, each with the first action of those a server asks for.
const CHECKED: [(&str, &str); 13] = [
    (report::KIND, ""),
    (format::KIND, ""),
    (secrets::KIND, ""),
    (storage::KIND, READ),
    (storage::FILES, FETCH),
    (sign_in::KIND, ""),
    (ci::KIND, ""),
    (studio::KIND, ""),
    (agent::KIND, ""),
    (publisher::KIND, publisher::PROPOSE),
    (MACHINES, OFFER),
    (browser::KIND, ""),
    (KIND, ""),
];

type Checked = std::result::Result<String, String>;

/// The checks of a plugin so far.
struct Checks {
    are_fine: bool,
}

impl Checks {
    /// Prints how one went.
    fn tell(&mut self, what: &str, checked: Checked) {
        match checked {
            Ok(note) if note.is_empty() => println!("  ✓ {what}"),
            Ok(note) => println!("  ✓ {what} ({note})"),
            Err(problem) => {
                self.are_fine = false;
                println!("  ✗ {what}: {problem}");
            }
        }
    }
}

async fn open(plugin: &Plugin, params: &impl Serialize) -> std::result::Result<SessionId, String> {
    let opened = timeout(SOON, plugin.open(params)).await.map_err(|_| "`open` was not answered".to_owned())?;
    opened.map(|(session, _)| session).map_err(|error| format!("`open` failed: {error}"))
}

async fn close(plugin: &Plugin, session: SessionId) -> Checked {
    let closed = timeout(SOON, plugin.ask(Method::Close, Some(session), None, &json!({}))).await;
    closed.map_err(|_| "`close` was not answered".to_owned())?.map_err(|error| format!("`close` failed: {error}"))?;
    Ok(String::new())
}

async fn stranger(plugin: &Plugin, target: &Target) -> Checked {
    let session = open(plugin, target).await?;
    let answer = timeout(SOON, plugin.ask(Method::Call, Some(session), Some("fly"), &json!({}))).await;
    plugin.tell(Method::Close, session);
    match answer {
        Ok(Err(error)) if error.code == ErrorCode::Unsupported => Ok(String::new()),
        Ok(Err(error)) => Err(format!("\"fly\" was answered with the code {:?} and not `unsupported`: {error}", error.code)),
        Ok(Ok(_)) => Err("\"fly\" was answered as if there were such an action".into()),
        Err(_) => Err("\"fly\" was not answered".into()),
    }
}

/// Neither a higher number nor a method that came later ends it.
async fn later(plugin: &Plugin) -> Checked {
    let unanswered = |what: &str| format!("{what} was not answered");
    let hello = plugin.ask(Method::Hello, None, None, &Hello { protocol: PROTOCOL_VERSION + 1 });
    let hello = timeout(SOON, hello).await.map_err(|_| unanswered("a `hello` with a higher protocol"))?;
    let hello = hello.map_err(|error| format!("a `hello` with a higher protocol was refused: {error}"))?;
    let manifest: Manifest = from_json(hello.as_deref()).map_err(|error| error.to_string())?;
    manifest.understood()?;
    let unknown = timeout(SOON, plugin.ask(Method::Unknown, None, None, &json!({}))).await;
    let answer = unknown.map_err(|_| unanswered("a method it does not know"))?;
    if !matches!(&answer, Ok(None)) && !matches!(&answer, Ok(Some(answer)) if answer.get() == "null") {
        return Err("a method it does not know has to be answered with null".into());
    }
    Ok(String::new())
}

/// With these, EveryTest can say what a wrong option should have been.
fn options_of(manifest: &Manifest) -> Checked {
    let Some(options) = &manifest.options else {
        return Err(
            "`hello` has no `options`. List them, each with `name` and `description`; an empty list if there are none".into()
        );
    };
    Ok(options.iter().map(|option| option.name.as_str()).collect::<Vec<_>>().join(", "))
}

/// Numbers, `true` and `false` are what they would be in a file, and everything else is a text.
pub fn read_option(value: &str) -> Value {
    match serde_json::from_str(value) {
        Ok(read @ (Value::Number(_) | Value::Bool(_))) => read,
        _ => value.into(),
    }
}

/// Sees whether a plugin does all that EveryTest needs of its kind, and answers whether it does.
pub async fn examine(name: &str, options: &[(String, String)], files: &[PathBuf]) -> Result<bool> {
    let directory = env::current_dir().unwrap_or_default();
    let program = locate(name, &directory).ok_or_else(|| Error::Setup(format!("there is no plugin \"{name}\"")))?;
    let options: Map<String, Value> = options.iter().map(|(key, value)| (key.clone(), read_option(value))).collect();
    let plugin = Plugin::start(&program, name).await?;
    let manifest = &plugin.manifest;
    println!("  {} {}, version {} of the messages", manifest.name, manifest.version, manifest.protocol);
    manifest.accepts(options.keys()).map_err(|error| Error::Setup(format!("the plugin {name}: {}", error.message)))?;
    let target = Target { directory, options };
    if manifest.kinds.is_empty() {
        return fixture::examine(&program, name, &target.directory, &target.options).await;
    }
    let is = |wanted: &str| manifest.kinds.iter().any(|kind| kind == wanted);
    let mut kinds = Vec::new();
    for (kind, question) in CHECKED {
        // With other options a plugin of several kinds may be another one of them.
        if is(kind) && (question.is_empty() || manifest.kinds.len() == 1 || knows(&plugin, &target, question).await) {
            kinds.push(kind);
        }
    }
    let has = |kinds: &[&str], wanted: &str| kinds.contains(&wanted);
    // Their checks look at both.
    if has(&kinds, storage::KIND) {
        kinds.retain(|kind| *kind != storage::FILES);
    }
    if has(&kinds, MACHINES) {
        kinds.retain(|kind| *kind != KIND);
    }
    if kinds.is_empty() {
        return Err(Error::Setup(format!(
            "its `kinds` are {}, and with these options there is nothing to check. There are checks for {}. One that is to be \
             tested has no `kinds`",
            manifest.kinds.join(", "),
            KINDS[1..].join(", ")
        )));
    }
    let mut are_fine = true;
    for kind in &kinds {
        if kinds.len() > 1 {
            println!("  As `{kind}`:");
        }
        are_fine &= examine_as(kind, &program, name, &target, files).await?;
    }
    Ok(are_fine)
}

async fn examine_as(kind: &str, program: &Path, name: &str, target: &Target, files: &[PathBuf]) -> Result<bool> {
    match kind {
        report::KIND => report::examine(program, name, target.clone()).await,
        format::KIND => format::examine(program, name, target, files).await,
        secrets::KIND => secrets::examine(program, name, target, files).await,
        storage::KIND | storage::FILES => storage::examine(program, name, target).await,
        sign_in::KIND => sign_in::examine(program, name, target).await,
        ci::KIND => ci::examine(program, name, target).await,
        studio::KIND => studio::examine(program, name, target, files).await,
        agent::KIND => agent::examine(program, name, target).await,
        publisher::KIND => publisher::examine(program, name, target).await,
        MACHINES => machines::examine(program, name, target).await,
        browser::KIND => browser::examine(program, name, &target.options).await,
        _ => {
            let plugin = Plugin::start(program, name).await?;
            let mut checks = Checks { are_fine: true };
            checks.tell("says which options it has", options_of(&plugin.manifest));
            let options = plugin.manifest.options.iter().flatten().map(|option| option.name.as_str()).collect::<Vec<_>>();
            let asks_a_server = door::ASKS.iter().all(|name| options.contains(name) && !target.options.contains_key(*name));
            let are_fine = if asks_a_server {
                from_server(plugin, program, name, target).await?
            } else {
                ways(plugin, program, name, target.clone()).await?
            };
            Ok(are_fine && checks.are_fine)
        }
    }
}

/// Whether the plugin has an answer to `action` with these options, be it that something is missing in the question.
async fn knows(plugin: &Plugin, target: &Target, action: &str) -> bool {
    let Ok((session, _events)) = plugin.open(target).await else { return true };
    let answer = timeout(SOON, plugin.ask(Method::Call, Some(session), Some(action), &json!({}))).await;
    plugin.tell(Method::Close, session);
    !matches!(answer, Ok(Err(error)) if error.code == ErrorCode::Unsupported)
}

/// The checks of a way to the machine that a server has for a run. This program stands in for both.
async fn from_server(plugin: Plugin, program: &Path, name: &str, target: &Target) -> Result<bool> {
    let door = Door::open().await.map_err(|source| Error::Io { context: "cannot stand in for a server".into(), source })?;
    let to = |is_gone: bool| {
        let mut options = target.options.clone();
        options.extend(door.options(is_gone));
        Target { directory: target.directory.clone(), options }
    };
    let checked = async {
        let mut checks = Checks { are_fine: true };
        checks.tell("gives up when the server refuses the run", refused(&plugin, &to(true)).await);
        Ok(ways(plugin, program, name, to(false)).await? && checks.are_fine)
    };
    tokio::select! {
        are_fine = checked => are_fine,
        () = door.answer(async || Ok(Some(door.here()))) => Ok(false),
    }
}

/// Whoever waits for a run that the server does not know would wait for nothing.
async fn refused(plugin: &Plugin, target: &Target) -> Checked {
    let opened = timeout(SOON, plugin.open(target)).await.map_err(|_| "`open` was not answered".to_owned())?;
    let (what, error) = match opened {
        Err(error) => ("open", error),
        Ok((session, _events)) => {
            let start = Start { command: "exit 0".into(), here: Vec::new() };
            let started = timeout(SOON, plugin.ask(Method::Call, Some(session), Some(START), &start)).await;
            plugin.tell(Method::Close, session);
            match started.map_err(|_| "`start` was not answered".to_owned())? {
                Err(error) => ("start", error),
                Ok(_) => return Err("the server knows no such run, and `start` was answered before that was clear".into()),
            }
        }
    };
    if error.code == ErrorCode::Invalid {
        return Ok(String::new());
    }
    Err(format!(
        "the server knows no such run, and `{what}` was answered with the code {:?} and not `invalid`: {error}",
        error.code
    ))
}

/// The checks of a plugin that is a way to a machine.
async fn ways(plugin: Plugin, program: &Path, name: &str, target: Target) -> Result<bool> {
    let options = target.options.clone();
    let target = Arc::new(target);
    let opened = plugin.open(&*target).await;
    let (session, _events) =
        opened.map_err(|error| Error::Setup(format!("the plugin {name} does not open a session: {error}")))?;
    plugin.tell(Method::Close, session);
    let [is_sandbox, stays] = [SANDBOX, STAYS].map(|kind| is(&plugin, kind));
    let can_keep = plugin.manifest.accepts([&client::FROM.to_owned()].into_iter()).is_ok();
    let way = Way::Plugin { plugin: Arc::new(plugin), target: Arc::clone(&target), is_here: true };
    let machine = Machine {
        name: name.to_owned(),
        connection: Connection::Plugin { plugin: program.display().to_string(), options },
        is_windows: false,
    };
    let mut passed = true;
    let mut tell = |what: &str, checked: Checked| {
        match &checked {
            Ok(more) if more.is_empty() => println!("  ✓ {what}"),
            Ok(more) => println!("  ✓ {what} ({more})"),
            Err(problem) => println!("  ✗ {what}\n      {}", problem.replace('\n', "\n      ")),
        }
        passed &= checked.is_ok();
        checked.is_ok()
    };
    if is_sandbox && !tell("can start on this computer", sandbox::can_start(&way).await) {
        return Ok(false);
    }
    tell("refuses an action it does not know", unknown_action(&way).await);
    tell("says what a program complained of, and how it ended", endings(&way).await);
    if !tell("starts EveryTest on the machine", starts(&way).await) {
        return Ok(false);
    }
    tell("passes on every byte as it is", every_byte(&way).await);
    tell("passes on a single byte at once", single_bytes(&way).await);
    tell("keeps two programs apart", two_programs(&way).await);
    tell("loses nothing when one side is slow", slow(&way).await);
    tell("goes on while a program never answers, and lets go of it", silent(&way).await);
    tell("tells the end of a program, after its last byte", the_end(&way).await);
    if is_sandbox {
        let mut checks = Checks { are_fine: true };
        sandbox::examine(&mut checks, &sandbox::Rooms { program, name, target: &target }, stays, can_keep).await;
        return Ok(passed && checks.are_fine);
    }
    tell("ends the program when its session is closed", closes(&way).await);
    tell("carries on a run after it was killed three times", broken_run(machine).await);
    Ok(passed)
}

async fn act(way: &Way, act: Act) -> std::result::Result<Agent, String> {
    launch(way, "the machine", false, act, &|text| println!("    {text}")).await.map_err(|trouble| trouble.to_string())
}

async fn unknown_action(way: &Way) -> Checked {
    let Way::Plugin { plugin, target, .. } = way else { return Ok(String::new()) };
    let (session, _events) = plugin.open(&**target).await.map_err(|error| format!("`open` failed: {error}"))?;
    let asked = timeout(SOON, plugin.ask(Method::Call, Some(session), Some("fly"), &json!({}))).await;
    plugin.tell(Method::Close, session);
    match asked {
        Ok(Err(error)) if error.code == ErrorCode::Unsupported => Ok(String::new()),
        Ok(Err(error)) => {
            Err(format!("the action \"fly\" was answered with the code {:?} and not `unsupported`: {error}", error.code))
        }
        Ok(Ok(_)) => Err("the action \"fly\" was answered as if there was one".to_owned()),
        Err(_) => Err("the action \"fly\" was not answered".to_owned()),
    }
}

/// Runs `command` on the machine, and answers what came on its stderr and how it ended.
async fn ending(plugin: &Plugin, target: &Target, command: &str) -> std::result::Result<(String, Ended), String> {
    let opened = timeout(SOON, plugin.open(target)).await.map_err(|_| "`open` was not answered".to_owned())?;
    let (session, mut events) = opened.map_err(|error| format!("`open` failed: {error}"))?;
    let started =
        plugin.ask(Method::Call, Some(session), Some(START), &Start { command: command.to_owned(), here: Vec::new() }).await;
    started.map_err(|error| format!("`start` failed: {error}"))?;
    let heard = timeout(SOON, async {
        let mut said = String::new();
        while let Some((event, data)) = events.recv().await {
            match event.as_str() {
                SAID => said += &from_json::<Said>(data.as_deref()).map_err(|error| error.to_string())?.text,
                ENDED => return Ok((said, from_json(data.as_deref()).map_err(|error| error.to_string())?)),
                _ => {}
            }
        }
        Err("the plugin stopped".to_owned())
    });
    let heard = heard.await.map_err(|_| format!("`{command}` ended, and there was no `ended`"))?;
    plugin.tell(Method::Close, session);
    heard
}

async fn endings(way: &Way) -> Checked {
    let Way::Plugin { plugin, target, .. } = way else { return Ok(String::new()) };
    let (said, ended) = ending(plugin, target, "echo not today >&2; exit 7").await?;
    if ended.code != Some(7) {
        // The shell of Windows prints all of it.
        let is_windows = said.contains("exit 7");
        return if is_windows {
            Ok("not on Windows".to_owned())
        } else {
            Err(format!("a program ended with 7, and `ended` said {}", json!(ended)))
        };
    }
    if !said.contains("not today") {
        return Err("a program wrote to its stderr, and there was no `said`".to_owned());
    }
    let (_, ended) = ending(plugin, target, "kill -9 $$").await?;
    match ended {
        Ended { lost: Some(_), .. } | Ended { code: Some(137), .. } => Ok(String::new()),
        _ => {
            let said = json!(ended);
            Err(format!("a program was killed with signal 9, and `ended` has to have the code 137 or `lost`; it said {said}"))
        }
    }
}

async fn starts(way: &Way) -> Checked {
    let began = Instant::now();
    act(way, Act::Echo).await?;
    let first = began.elapsed();
    let began = Instant::now();
    act(way, Act::Echo).await?;
    Ok(format!("{} ms, the first time {} ms", began.elapsed().as_millis(), first.as_millis()))
}

/// Bytes of every value, in an order that shows when some are missing.
fn sample(length: usize, seed: u64) -> Vec<u8> {
    let mut state = seed;
    let next = || {
        state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (state >> 56) as u8
    };
    std::iter::repeat_with(next).take(length).collect()
}

/// Sends `sent` to a program that sends it back, and says how that failed. `pause` is made after each piece that is read.
async fn there_and_back(mut agent: Agent, sent: Vec<u8>, pause: Duration) -> std::result::Result<Agent, String> {
    let mut writer = agent.stream.writer;
    let expected = sent.clone();
    let writing = tokio::spawn(async move {
        let _ = writer.write_all(&sent).await;
        let _ = writer.flush().await;
        writer
    });
    let mut read = 0;
    let mut buffer = vec![0; 256 * 1024];
    while read < expected.len() {
        let count = timeout(SOON * 3, agent.reader.read(&mut buffer)).await;
        let count = count.map_err(|_| format!("after {read} of {} bytes nothing more came", expected.len()))?;
        let count = count.map_err(|error| error.to_string())?;
        if count == 0 {
            return Err(format!("it ended after {read} of {} bytes: {}", expected.len(), agent.stream.told.text()));
        }
        let wanted = &expected[read..expected.len().min(read + count)];
        if let Some(at) = buffer[..count].iter().zip(wanted).position(|(got, wanted)| got != wanted) {
            return Err(format!(
                "byte {} of {} was {:#04x} and came back as {:#04x}",
                read + at,
                expected.len(),
                wanted[at],
                buffer[at]
            ));
        }
        if count > wanted.len() {
            return Err("more came back than was sent".to_owned());
        }
        read += count;
        sleep(pause).await;
    }
    agent.stream.writer = writing.await.map_err(|error| error.to_string())?;
    Ok(agent)
}

async fn every_byte(way: &Way) -> Checked {
    let agent = act(way, Act::Echo).await?;
    let length = 8 << 20;
    let began = Instant::now();
    there_and_back(agent, sample(length, 1), Duration::ZERO).await?;
    let speed = length as f64 / f64::from(1 << 20) / began.elapsed().as_secs_f64();
    Ok(format!("{speed:.0} MB/s there and back"))
}

async fn single_bytes(way: &Way) -> Checked {
    let mut agent = act(way, Act::Echo).await?;
    let mut times = Vec::new();
    for byte in 0..20 {
        let began = Instant::now();
        agent = there_and_back(agent, vec![byte], Duration::ZERO).await?;
        times.push(began.elapsed());
    }
    times.sort_unstable();
    Ok(format!("{:.1} ms there and back", times[times.len() / 2].as_secs_f64() * 1000.0))
}

async fn two_programs(way: &Way) -> Checked {
    let (first, second) = (act(way, Act::Echo).await?, act(way, Act::Echo).await?);
    let first = there_and_back(first, sample(1 << 20, 2), Duration::ZERO);
    let second = there_and_back(second, sample(1 << 20, 3), Duration::ZERO);
    let (first, second) = tokio::join!(first, second);
    first?;
    second?;
    Ok(String::new())
}

async fn slow(way: &Way) -> Checked {
    let agent = act(way, Act::Echo).await?;
    there_and_back(agent, sample(4 << 20, 4), Duration::from_millis(50)).await?;
    Ok(String::new())
}

async fn silent(way: &Way) -> Checked {
    let mut agent = act(way, Act::Silence).await?;
    let _ = timeout(Duration::from_millis(500), agent.stream.writer.write_all(b"anyone there?\n")).await;
    if timeout(Duration::from_secs(1), agent.reader.read_u8()).await.is_ok() {
        return Err("something came from a program that says nothing".to_owned());
    }
    // In a new sandbox it may take a while to start.
    let other = act(way, Act::Echo).await?;
    let other = timeout(SOON, there_and_back(other, vec![1], Duration::ZERO)).await;
    other.map_err(|_| "no other program could be used meanwhile".to_owned())??;
    if let (Way::Plugin { plugin, .. }, crate::stream::Ends::Session { session, .. }) = (way, &agent.stream.ends) {
        let closed = timeout(SOON, plugin.ask(Method::Close, Some(*session), None, &())).await;
        closed.map_err(|_| "`close` was not answered".to_owned())?.map_err(|error| format!("`close` failed: {error}"))?;
    }
    Ok(String::new())
}

async fn the_end(way: &Way) -> Checked {
    let mut agent = act(way, Act::Leave).await?;
    let mut said = Vec::new();
    let read = timeout(SOON, agent.reader.read_to_end(&mut said)).await;
    let _ = read.map_err(|_| "the program ended, and there was no `ended`".to_owned())?;
    if said.len() != Act::LAST_WORDS {
        return Err(format!("the program wrote {} bytes before it ended, and {} came", Act::LAST_WORDS, said.len()));
    }
    Ok(String::new())
}

async fn closes(way: &Way) -> Checked {
    let first = act(way, Act::Alone).await?;
    drop(first);
    let mut second = act(way, Act::Alone).await?;
    let is_alone = timeout(SOON, second.reader.read_u8()).await;
    match is_alone {
        Ok(Ok(b'y')) => Ok(String::new()),
        Ok(Ok(_)) => Err("5 s after `close`, the program was still running on the machine".to_owned()),
        _ => Err("the next program said nothing".to_owned()),
    }
}

/// Runs a test whose connection breaks several times, and sees that each line comes once.
async fn broken_run(machine: Machine) -> Checked {
    let folder = cache().unwrap_or_else(env::temp_dir).join("remote/check");
    let result = try_broken_run(machine, &folder).await;
    let _ = fs::remove_dir_all(&folder);
    result
}

async fn try_broken_run(machine: Machine, folder: &PathBuf) -> Checked {
    let test = format!(
        "import {{ test }} from 'everytest';\ntest('counts', async () => {{\n  for (let line = 1; line <= {LINES}; line++) {{\n    \
         console.log(`line ${{line}}`);\n    await new Promise(resolve => setTimeout(resolve, 50));\n  }}\n}});\n"
    );
    let written = fs::create_dir_all(folder).and_then(|()| fs::write(folder.join("counts.spec.ts"), test));
    written.map_err(|error| error.to_string())?;
    let said = Mutex::new(String::new());
    let show = |output: Output| {
        if let Output::Out(text) | Output::Err(text) = output {
            said.lock().unwrap().push_str(&text);
        }
    };
    let ending = client::check_breaking(machine, folder, Options::default(), &show, &BREAKS).await;
    let said = said.into_inner().unwrap_or_default();
    let lines: Vec<_> = said.lines().filter_map(|line| line.trim().strip_prefix("line ")?.parse::<usize>().ok()).collect();
    match ending.map_err(|error| error.to_string())? {
        Ending::Passed if lines.iter().copied().eq(1..=LINES) => Ok(String::new()),
        Ending::Passed => Err(format!("the test printed the numbers from 1 to {LINES}, and these came: {lines:?}")),
        _ => Err(format!("the test should pass:\n{said}")),
    }
}
