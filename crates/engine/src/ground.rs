//! What has to be there before the tests: steps that set up the project, and what runs beside it.

use std::{
    collections::{HashMap, HashSet},
    fs,
    io::{self, Read},
    net::TcpListener,
    path::{Path, PathBuf},
    process::Stdio,
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use tokio::{
    io::{AsyncRead, AsyncReadExt},
    time::timeout,
};

use crate::{
    Error, Result,
    output::Console,
    starting,
    web_server::{Tied, WebServer, shell},
};

/// Where a project notes what was set up. It is in the project, so that both are gone together.
const NOTES: &str = ".everytest/setup";
/// The note that names the files a setup made.
const MADE: &str = "made";
/// How much of what a failed step printed is shown.
const SHOWN: usize = 40;
/// How long the output of a step that ended may still take to arrive.
const LAST_WORDS: Duration = Duration::from_millis(500);

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Ground {
    /// Where the commands run.
    pub folder: PathBuf,
    /// The folder of the whole project, if that is another one.
    pub root: Option<PathBuf>,
    pub services: Vec<Service>,
    /// What stands for the services that somebody else has started already, such as `{db.url}` and its value.
    pub known: Vec<(String, String)>,
    pub steps: Vec<Step>,
    pub servers: Vec<Server>,
    /// Variables that all of it and the tests see. Like the commands, they can have `{app.port}` and `{app.url}`.
    pub env: Vec<(String, String)>,
    /// The names of variables whose values are not shown to anyone.
    pub secrets: Vec<String>,
}

/// A server that a plugin starts. It is there before the steps, and new in every run.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Service {
    pub name: String,
    pub plugin: String,
    pub options: Map<String, Value>,
    /// The actions whose answers somebody wants to know besides the address, such as `management`.
    pub asks: Vec<String>,
}

/// A command that gets the project ready.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Step {
    pub run: String,
    /// It runs again only when one of these files has changed. Without any said, it always does.
    pub when: Option<Vec<PathBuf>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Server {
    pub name: String,
    pub run: String,
    /// The address that answers once it is ready.
    pub ready: String,
    /// How many milliseconds that may take.
    pub within: u64,
    /// The one it was given, if it asked for one.
    #[serde(skip)]
    pub port: Option<u16>,
}

impl Ground {
    /// Gives every server that asks for it with `{port}` a port that is free, and puts the variables into `env`.
    /// `known` is what else stands for something.
    pub(crate) fn settle(&mut self, mut known: Vec<(String, String)>, env: &mut HashMap<String, String>) -> Result<()> {
        // All are held until every one is known, so that no two get the same.
        let mut held = Vec::new();
        for server in &mut self.servers {
            if [&server.run, &server.ready].iter().any(|text| text.contains("{port}")) {
                let listener = TcpListener::bind("127.0.0.1:0").map_err(Error::io("there is no free port"))?;
                let port = listener.local_addr().map_err(Error::io("there is no free port"))?.port();
                held.push(listener);
                server.port = Some(port);
                for text in [&mut server.run, &mut server.ready] {
                    *text = text.replace("{port}", &port.to_string());
                }
            }
            let (scheme, rest) = server.ready.split_once("://").unwrap_or_default();
            let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
            let port = host.rsplit_once(':').map_or(if scheme == "https" { "443" } else { "80" }, |(_, port)| port);
            known.push((format!("{{{}.port}}", server.name), port.to_owned()));
            known.push((format!("{{{}.url}}", server.name), format!("{scheme}://{host}")));
        }
        let fill = |text: &str| known.iter().fold(text.to_owned(), |text, (name, value)| text.replace(name, value));
        for text in self.steps.iter_mut().map(|step| &mut step.run).chain(self.servers.iter_mut().map(|server| &mut server.run)) {
            *text = fill(text);
        }
        env.extend(self.env.iter().map(|(name, value)| (name.clone(), fill(value))));
        Ok(())
    }

    /// Does the steps whose files have changed.
    pub(crate) async fn set_up(&self, env: &HashMap<String, String>, console: &Console) -> Result<()> {
        let mut before = None;
        let done = self.do_steps(env, console, &mut before).await;
        if let Some(before) = before {
            let root = self.root();
            let made = files(root).into_iter().filter(|file| !before.contains(file)).chain(made(root));
            let made: HashSet<_> = made.filter_map(|file| Some(file.strip_prefix(root).ok()?.to_str()?.to_owned())).collect();
            self.write(MADE, &json!(made).to_string())?;
        }
        done
    }

    /// `before` gets the files that were there before the first step that is done.
    async fn do_steps(
        &self,
        env: &HashMap<String, String>,
        console: &Console,
        before: &mut Option<HashSet<PathBuf>>,
    ) -> Result<()> {
        // What a step makes can be what the next one starts from, so a change goes on to those after it.
        let mut start = String::new();
        for step in &self.steps {
            let Some(files) = &step.when else {
                before.get_or_insert_with(|| files(self.root()));
                self.take(step, env, console).await?;
                continue;
            };
            let state = self.state(step, files, &start)?;
            let mark = self.mark(step);
            let note = self.root().join(NOTES).join(&mark);
            if fs::read_to_string(&note).ok().as_ref() != Some(&state) {
                before.get_or_insert_with(|| self::files(self.root()));
                // Half of it may be done when it fails.
                let _ = fs::remove_file(&note);
                self.take(step, env, console).await?;
                self.write(&mark, &state)?;
            }
            start = state;
        }
        Ok(())
    }

    /// What the files say that a step waits for. When it is another, the steps have to be done again.
    pub(crate) fn basis(&self) -> Vec<Option<String>> {
        let state = |step: &Step| step.when.as_ref().map(|files| self.state(step, files, "").ok());
        self.steps.iter().filter_map(state).collect()
    }

    async fn take(&self, step: &Step, env: &HashMap<String, String>, console: &Console) -> Result<()> {
        let began = Instant::now();
        console.line(format_args!("  Setting up: {}", step.run));
        let mut command = shell(&step.run);
        command.current_dir(&self.folder).env_clear().envs(env);
        command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut process = starting::start(&mut command).map_err(Error::io(format!("cannot run `{}`", step.run)))?;
        // Whoever stops the run stops this too, with all it started.
        let group = Tied::to(&process).map_err(Error::io(format!("cannot run `{}`", step.run)))?;
        let (output, errors) = (process.stdout.take(), process.stderr.take());
        let (mut said, mut complained) = (Vec::new(), Vec::new());
        let status = {
            let reading = async { tokio::join!(gather(output, &mut said), gather(errors, &mut complained)) };
            tokio::pin!(reading);
            tokio::select! {
                _ = &mut reading => process.wait().await,
                // What it left running can keep the pipes open.
                status = process.wait() => {
                    let _ = timeout(LAST_WORDS, &mut reading).await;
                    status
                }
            }
        };
        let status = status.map_err(Error::io(format!("cannot wait for `{}`", step.run)))?;
        if status.success() {
            group.leave();
            console.line(format_args!("  Set up in {:.1}s", began.elapsed().as_secs_f64()));
            return Ok(());
        }
        said.extend(complained);
        let said = String::from_utf8_lossy(&said).into_owned();
        let lines: Vec<_> = said.trim_end().lines().collect();
        let shown = lines[lines.len().saturating_sub(SHOWN)..].iter().map(|line| format!("\n    {line}")).collect::<String>();
        Err(Error::Setup(format!("the setup `{}` failed ({status}), so no test ran:{shown}", step.run)))
    }

    /// Says what `step` starts from: its command, its files, and what the step before started from.
    fn state(&self, step: &Step, files: &[PathBuf], before: &str) -> Result<String> {
        let mut hasher = Sha256::new();
        let mut add = |part: &[u8]| {
            hasher.update((part.len() as u64).to_le_bytes());
            hasher.update(part);
        };
        add(before.as_bytes());
        add(step.run.as_bytes());
        for file in files {
            let path = self.folder.join(file);
            add(file.to_string_lossy().as_bytes());
            let mut content = Vec::new();
            fs::File::open(&path)
                .and_then(|mut file| file.read_to_end(&mut content))
                .map_err(Error::io(format!("cannot read {}", path.display())))?;
            add(&content);
        }
        Ok(hasher.finalize().iter().map(|byte| format!("{byte:02x}")).collect())
    }

    /// The name of the note about the state that a step was last done for.
    fn mark(&self, step: &Step) -> String {
        let place = format!("{} {}", self.folder.display(), step.run);
        Sha256::digest(place.as_bytes()).iter().take(12).map(|byte| format!("{byte:02x}")).collect()
    }

    fn root(&self) -> &Path {
        self.root.as_deref().unwrap_or(&self.folder)
    }

    fn write(&self, note: &str, text: &str) -> Result<()> {
        let file = self.root().join(NOTES).join(note);
        let written = file.parent().map_or(Ok(()), fs::create_dir_all).and_then(|()| fs::write(&file, text));
        written.map_err(Error::io(format!("cannot write {}", file.display())))
    }

    pub(crate) fn web_servers(&self, env: &HashMap<String, String>) -> Vec<WebServer> {
        self.servers.iter().map(|server| WebServer::of_ground(server, &self.folder, env)).collect()
    }
}

/// Files that a setup made under `root`, and what is noted there about it. They are no work of a test.
pub fn made(root: &Path) -> HashSet<PathBuf> {
    let notes = root.join(NOTES);
    let made = fs::read(notes.join(MADE)).ok().and_then(|text| serde_json::from_slice::<HashSet<PathBuf>>(&text).ok());
    made.into_iter().flatten().map(|path| root.join(path)).chain(files(&notes)).collect()
}

/// All files under `root`, without those of packages and of Git.
fn files(root: &Path) -> HashSet<PathBuf> {
    let (mut found, mut folders) = (HashSet::new(), vec![root.to_owned()]);
    while let Some(folder) = folders.pop() {
        for item in fs::read_dir(folder).into_iter().flatten().flatten() {
            if !item.file_type().is_ok_and(|kind| kind.is_dir()) {
                found.insert(item.path());
            } else if item.file_name() != "node_modules" && item.file_name() != ".git" {
                folders.push(item.path());
            }
        }
    }
    found
}

async fn gather(output: Option<impl AsyncRead + Unpin>, into: &mut Vec<u8>) -> io::Result<()> {
    if let Some(mut output) = output {
        output.read_to_end(into).await?;
    }
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use tokio::sync::mpsc;

    use super::*;

    fn ground(name: &str, steps: &[(&str, Option<&str>)]) -> Ground {
        let folder = std::env::temp_dir().join(format!("everytest-ground-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("lock"), "1").unwrap();
        let step = |(run, when): &(&str, Option<&str>)| Step { run: (*run).to_owned(), when: when.map(|when| vec![when.into()]) };
        Ground { folder, steps: steps.iter().map(step).collect(), ..Ground::default() }
    }

    fn env() -> HashMap<String, String> {
        std::env::var("PATH").map(|path| HashMap::from([("PATH".to_owned(), path)])).unwrap_or_default()
    }

    fn done(ground: &Ground) -> String {
        fs::read_to_string(ground.folder.join("done")).unwrap_or_default()
    }

    #[test]
    fn gives_every_server_a_port_of_its_own() {
        let server = |name: &str, run: &str, ready: &str| Server {
            name: name.to_owned(),
            run: run.to_owned(),
            ready: ready.to_owned(),
            within: 60_000,
            port: None,
        };
        let servers = vec![
            server("queue", "queue {port}", "http://localhost:{port}/health"),
            server("app", "app --queue {queue.url}", "https://example.test"),
        ];
        let text = "{queue.port} {app.port} {app.url} {other}".to_owned();
        let mut first = HashMap::new();
        let mut ground = Ground { servers, env: vec![("ALL".to_owned(), text)], ..Ground::default() };
        ground.settle(vec![("{db.url}".to_owned(), "db://here".to_owned())], &mut first).unwrap();
        let port = ground.servers[0].port.unwrap();
        assert_eq!(ground.servers[0].run, format!("queue {port}"));
        assert_eq!(ground.servers[0].ready, format!("http://localhost:{port}/health"));
        assert_eq!(ground.servers[1].run, format!("app --queue http://localhost:{port}"));
        assert_eq!(first["ALL"], format!("{port} 443 https://example.test {{other}}"));
        assert_eq!(ground.servers[1].port, None);
    }

    #[tokio::test]
    async fn does_a_step_again_only_when_its_files_change() {
        let steps = [("printf a >> done", Some("lock")), ("printf b >> done", Some("done-by-hand")), ("printf c >> done", None)];
        let ground = ground("again", &steps);
        fs::write(ground.folder.join("done-by-hand"), "").unwrap();
        let console = Console::default();
        ground.set_up(&env(), &console).await.unwrap();
        ground.set_up(&env(), &console).await.unwrap();
        assert_eq!(done(&ground), "abcc");
        fs::write(ground.folder.join("lock"), "2").unwrap();
        ground.set_up(&env(), &console).await.unwrap();
        assert_eq!(done(&ground), "abccabc", "what comes after a changed step starts from another state");
        fs::remove_dir_all(&ground.folder).unwrap();
    }

    #[tokio::test]
    async fn a_project_that_was_moved_is_still_set_up_and_a_new_one_is_not() {
        let ground = ground("moved", &[("printf a >> done", Some("lock"))]);
        let console = Console::default();
        ground.set_up(&env(), &console).await.unwrap();
        // The folder is a new one, as one that was copied up from a disk that nobody writes to.
        let copy = ground.folder.with_extension("copy");
        let copied = shell(&format!("cp -R '{}' '{}'", ground.folder.display(), copy.display())).status().await.unwrap();
        assert!(copied.success());
        fs::remove_dir_all(&ground.folder).unwrap();
        fs::rename(&copy, &ground.folder).unwrap();
        ground.set_up(&env(), &console).await.unwrap();
        assert_eq!(done(&ground), "a");
        assert!(made(&ground.folder).contains(&ground.folder.join("done")));
        assert!(!made(&ground.folder).contains(&ground.folder.join("lock")));
        fs::remove_dir_all(&ground.folder).unwrap();
        fs::create_dir_all(&ground.folder).unwrap();
        fs::write(ground.folder.join("lock"), "1").unwrap();
        ground.set_up(&env(), &console).await.unwrap();
        assert_eq!(done(&ground), "a");
        fs::remove_dir_all(&ground.folder).unwrap();
    }

    #[tokio::test]
    async fn tells_what_a_failed_step_said_and_does_it_again() {
        let ground = ground("fails", &[("printf a >> done; echo no network >&2; exit 7", Some("lock"))]);
        let (sender, _output) = mpsc::unbounded_channel();
        let console = Console::default();
        console.connect(Some(sender));
        for _ in 0..2 {
            let problem = ground.set_up(&env(), &console).await.unwrap_err().to_string();
            assert!(problem.contains("exit status: 7") && problem.ends_with("\n    no network"), "{problem}");
        }
        assert_eq!(done(&ground), "aa");
        fs::remove_dir_all(&ground.folder).unwrap();
    }

    #[tokio::test]
    async fn a_step_that_is_given_up_leaves_nothing_running() {
        let ground = ground("ends", &[("(sleep 1; touch late) & wait", None)]);
        let (env, console) = (env(), Console::default());
        let given_up = timeout(Duration::from_millis(200), ground.set_up(&env, &console)).await;
        assert!(given_up.is_err());
        tokio::time::sleep(Duration::from_millis(1300)).await;
        assert!(!ground.folder.join("late").exists());
        fs::remove_dir_all(&ground.folder).unwrap();
    }
}
