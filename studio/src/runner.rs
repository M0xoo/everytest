//! The engine, run in the background.

use std::{
    env, fs,
    io::{BufRead, BufReader, Read},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex, OnceLock},
    thread,
};

use everytest_protocol::event::Event;

pub enum News {
    Happened(Box<Event>),
    /// It is over: whether all went well, and what it said on stderr.
    Over {
        is_ok: bool,
        said: String,
    },
}

#[derive(Default)]
struct Process {
    child: Option<Child>,
    is_stopped: bool,
}

/// One run of the engine; dropping it stops it.
pub struct Run(Arc<Mutex<Process>>);

impl Drop for Run {
    fn drop(&mut self) {
        let mut process = self.0.lock().unwrap();
        process.is_stopped = true;
        if let Some(child) = &mut process.child {
            let _ = child.kill();
        }
    }
}

/// Where commands are. An app that was not started in a terminal has to ask the shell of the user.
fn path() -> &'static str {
    static PATH: OnceLock<String> = OnceLock::new();
    PATH.get_or_init(|| {
        let own = env::var("PATH").unwrap_or_default();
        if env::var_os("TERM").is_some() || cfg!(windows) {
            return own;
        }
        let shell = env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".into());
        let asked = Command::new(shell).args(["-lic", "printf '\\n%s' \"$PATH\""]).stdin(Stdio::null()).output();
        let said = asked.map(|asked| String::from_utf8_lossy(&asked.stdout).into_owned()).unwrap_or_default();
        said.lines().last().filter(|last| last.contains('/')).map_or(own, ToOwned::to_owned)
    })
}

/// The engine of the project, or else the one that is installed.
fn engine(root: &Path) -> Option<PathBuf> {
    if let Some(given) = env::var_os("EVERYTEST") {
        return Some(given.into());
    }
    let name = format!("everytest{}", env::consts::EXE_SUFFIX);
    let of_project = root.ancestors().map(|folder| folder.join("node_modules/.bin"));
    let next_to_me = env::current_exe().ok().and_then(|me| Some(me.parent()?.to_owned()));
    let home = env::home_dir();
    let home = [".everytest/bin", ".cargo/bin"].into_iter().filter_map(|folder| Some(home.as_ref()?.join(folder)));
    let folders = of_project.chain(next_to_me).chain(env::split_paths(path())).chain(home);
    folders.map(|folder| folder.join(&name)).find(|file| fs::metadata(file).is_ok_and(|file| file.is_file()))
}

/// Starts the engine. `tell` hears what happens on another thread, `Over` last.
pub fn start(root: &Path, arguments: &[String], tell: impl Fn(News) + Send + 'static) -> Run {
    let process = Arc::<Mutex<Process>>::default();
    let run = Run(Arc::clone(&process));
    let (root, arguments) = (root.to_owned(), arguments.to_vec());
    // Finding and starting it can take a moment, and the window is not to wait for that.
    thread::spawn(move || {
        let (is_ok, said) = go(&root, &arguments, &process, &tell).unwrap_or_else(|problem| (false, problem));
        tell(News::Over { is_ok, said });
    });
    run
}

fn go(root: &Path, arguments: &[String], process: &Mutex<Process>, tell: &impl Fn(News)) -> Result<(bool, String), String> {
    let engine = engine(root).ok_or("Studio needs the everytest command, and it is not installed.")?;
    let mut command = Command::new(engine);
    command.arg("check").arg("--watch").args(arguments).current_dir(root).env("PATH", path());
    command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = command.spawn().map_err(|error| format!("everytest does not start: {error}"))?;
    let (out, err) = (child.stdout.take(), child.stderr.take());
    {
        let mut process = process.lock().unwrap();
        if process.is_stopped {
            let _ = child.kill();
        }
        process.child = Some(child);
    }
    let said = thread::spawn(move || {
        let mut said = Vec::new();
        let _ = err.map(|mut err| err.read_to_end(&mut said));
        String::from_utf8_lossy(&said).into_owned()
    });
    for line in out.into_iter().flat_map(|out| BufReader::new(out).lines().map_while(Result::ok)) {
        if let Ok(event) = serde_json::from_str(&line) {
            tell(News::Happened(Box::new(event)));
        }
    }
    let said = said.join().unwrap_or_default();
    let ended = process.lock().unwrap().child.as_mut().map(Child::wait);
    Ok((ended.is_some_and(|ended| ended.is_ok_and(|status| status.success())), said))
}
