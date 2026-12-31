//! One terminal and the program in it.

use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard},
    time::Duration,
};

use everytest_plugin_sdk::{PluginError, Result, Setup, Typed, View, from_json, phases, types_into};
use serde::Deserialize;
use serde_json::Value;
use tokio::{
    sync::{Mutex as Turn, watch},
    time::{Instant, timeout, timeout_at},
};

use crate::{
    film::Film,
    picture::Painter,
    pty::{self, Child, Echo, Line, Pty, Size},
    screen::Screen,
};

/// How long programs get to end by themselves when their terminal closes.
const FAREWELL: Duration = Duration::from_millis(500);
/// A program that says it is drawing, and then never that it is done, is looked at anyway.
const LONGEST_DRAWING: Duration = Duration::from_millis(200);
/// A program that printed nothing for this long is done with the last key.
const QUIET: Duration = Duration::from_millis(10);
const LONGEST_REACTION: Duration = Duration::from_millis(100);
/// How much of what was printed a report shows.
const SHOWN_LINES: usize = 60;

/// The options of a terminal, of which `run()` can change each.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct Options {
    columns: Option<u16>,
    rows: Option<u16>,
    cwd: Option<PathBuf>,
    /// Added to the environment of the test, or removed from it when null.
    env: serde_json::Map<String, Value>,
    /// For `run()`: how long it may take.
    timeout: Option<f64>,
}

impl Options {
    pub fn parse(value: Option<&Value>) -> Result<Self> {
        let Some(value) = value.filter(|value| !value.is_null()) else { return Ok(Self::default()) };
        // The error of serde would quote it, and it can hold secrets.
        if value.get("env").is_some_and(|env| !env.is_object()) {
            return Err(PluginError::invalid("env has to be an object of names and values"));
        }
        Self::deserialize(value).map_err(|error| PluginError::invalid(error.to_string()))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Program {
    None,
    Running,
    Ended(i32),
}

pub struct State {
    pub screen: Screen,
    pub program: Program,
    command: String,
    film: Option<Film>,
}

impl State {
    fn print(&mut self, bytes: &[u8]) {
        self.screen.feed(bytes);
        if let Some(film) = &mut self.film {
            film.print(bytes);
        }
    }

    /// Makes room for another program.
    fn start(&mut self, size: Size, command: String) {
        self.screen = Screen::new(size.columns.into(), size.rows.into());
        self.program = Program::Running;
        self.command = command;
        if let Some(film) = &mut self.film {
            film.start(size.columns.into(), size.rows.into());
        }
    }
}

struct Running {
    pty: Pty,
    /// Held while writing, so that what two calls type does not mix. It has the time of the last key that may have made
    /// the program do something, unless that is settled.
    turn: Turn<Option<Instant>>,
}

pub struct Terminal {
    setup: Setup,
    options: Options,
    size: Mutex<Size>,
    shared: Arc<Shared>,
    running: Mutex<Option<Arc<Running>>>,
    /// The last command that ran without a terminal, and what it printed.
    pub last_exec: Mutex<Option<(String, i32, String)>>,
}

struct Shared {
    state: Mutex<State>,
    changed: watch::Sender<()>,
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap()
    }
}

/// A command as a test writes it: a line for the shell, or a program and its arguments.
pub fn command_line(value: &Value) -> Result<Line> {
    let parts: Vec<_> = match value {
        Value::String(line) => return Ok(Line::Shell(line.clone())),
        Value::Array(parts) => parts.iter().filter_map(|part| part.as_str().map(ToOwned::to_owned)).collect(),
        _ => Vec::new(),
    };
    if parts.is_empty() {
        Err(PluginError::invalid("expected a command, or a list of a program and its arguments"))
    } else {
        Ok(Line::Program(parts))
    }
}

impl Terminal {
    pub fn new(setup: Setup) -> Result<Self> {
        let options: Option<Value> = setup.options.as_deref().map(|options| from_json(Some(options))).transpose()?;
        let options = Options::parse(options.as_ref())?;
        let size = Size { columns: options.columns.unwrap_or(80), rows: options.rows.unwrap_or(24) };
        let screen = Screen::new(size.columns.into(), size.rows.into());
        let state = State { screen, program: Program::None, command: String::new(), film: None };
        let shared = Shared { state: Mutex::new(state), changed: watch::Sender::default() };
        Ok(Self {
            setup,
            options,
            size: Mutex::new(size),
            shared: Arc::new(shared),
            running: Mutex::default(),
            last_exec: Mutex::default(),
        })
    }

    pub fn state(&self) -> MutexGuard<'_, State> {
        self.shared.state()
    }

    pub fn command(&self, line: &Line, options: &Options) -> Result<tokio::process::Command> {
        let mut env = self.setup.env.clone();
        for (name, value) in self.options.env.iter().chain(&options.env) {
            pty::forget(&mut env, name);
            match value {
                Value::Null => {}
                Value::String(text) => drop(env.insert(name.clone(), text.clone())),
                other => drop(env.insert(name.clone(), other.to_string())),
            }
        }
        let directory = options.cwd.as_ref().or(self.options.cwd.as_ref());
        let directory = directory.map_or_else(|| self.setup.directory.clone(), |cwd| self.setup.directory.join(cwd));
        pty::command(line, &directory, &env).map_err(|error| cannot_run(line, &error))
    }

    pub fn run(&self, line: &Line, shown: String, options: &Options) -> Result<()> {
        let mut running = self.running.lock().unwrap();
        if self.state().program == Program::Running {
            return Err(PluginError::invalid(format!("{} is still running in this terminal", self.state().command)));
        }
        let size = {
            let mut size = self.size.lock().unwrap();
            *size = Size { columns: options.columns.unwrap_or(size.columns), rows: options.rows.unwrap_or(size.rows) };
            *size
        };
        checked(size)?;
        let (pty, child) = pty::start(self.command(line, options)?, size).map_err(|error| cannot_run(line, &error))?;
        self.state().start(size, shown);
        let program = Arc::new(Running { pty, turn: Turn::default() });
        *running = Some(Arc::clone(&program));
        tokio::spawn(watch_program(Arc::clone(&self.shared), program, child));
        Ok(())
    }

    /// Waits for what the last key set off. No person could press `Control+c` before a shell has started a program, or
    /// type so soon after `Escape` that it means `Alt`.
    async fn react(&self, pressed: Instant) {
        let mut changes = self.shared.changed.subscribe();
        let end = pressed + LONGEST_REACTION;
        let mut quiet = pressed + QUIET;
        let began = Instant::now();
        let mut changed = began;
        while timeout_at(quiet.min(end), changes.changed()).await.is_ok() && Instant::now() < end {
            changed = Instant::now();
            quiet = changed + QUIET;
        }
        phases::note(phases::HANDLE, None, began, changed - began);
        // That it was the last change is only known now.
        phases::note(phases::NOTICE, None, changed, changed.elapsed());
    }

    /// Types something, made by `bytes` from what the program asked of its terminal.
    pub async fn send(&self, bytes: impl FnOnce(&Screen) -> Result<Vec<u8>>) -> Result<()> {
        self.send_text("", bytes).await.map(drop)
    }

    /// The same for a `text` that someone types. Answers whether it went where a password goes.
    pub async fn send_text(&self, text: &str, bytes: impl FnOnce(&Screen) -> Result<Vec<u8>>) -> Result<Typed> {
        let program = self.running()?;
        let bytes = bytes(&self.state().screen)?;
        let mut turn = program.turn.lock().await;
        if let Some(pressed) = turn.take() {
            self.react(pressed).await;
        }
        // Only now: the last key may have made the program ask for a password.
        let echo = program.pty.echo();
        // One that shows by itself what is typed has yet to do so.
        if echo != Echo::Program && !text.is_empty() {
            types_into(text, echo == Echo::Nobody);
        }
        let before = self.count(text);
        program.pty.write(&bytes).await.map_err(PluginError::internal)?;
        *turn = bytes.iter().any(u8::is_ascii_control).then(Instant::now);
        drop(turn);
        let is_secret = match echo {
            Echo::Nobody => true,
            Echo::Program if !text.trim().is_empty() => !self.comes_up(text, before).await,
            _ => false,
        };
        Ok(Typed { is_secret })
    }

    /// How often the screen says `text`, wherever its lines break.
    fn count(&self, text: &str) -> usize {
        let packed = |text: &str| text.split_whitespace().collect::<String>();
        let text = packed(text);
        if text.is_empty() { 0 } else { packed(&self.state().screen.lines().concat()).matches(&text).count() }
    }

    /// Waits for a program that shows by itself what is typed. One that asks for a password shows dots, or nothing.
    async fn comes_up(&self, text: &str, before: usize) -> bool {
        let mut changes = self.shared.changed.subscribe();
        let end = Instant::now() + LONGEST_REACTION;
        let mut quiet = end;
        loop {
            if self.count(text) > before {
                return true;
            }
            let is_running = self.state().program == Program::Running;
            if !is_running || !matches!(timeout_at(quiet.min(end), changes.changed()).await, Ok(Ok(()))) {
                return false;
            }
            quiet = Instant::now() + QUIET;
        }
    }

    fn running(&self) -> Result<Arc<Running>> {
        let state = self.state();
        match state.program {
            Program::None => Err(PluginError::invalid("nothing runs in this terminal; start it with run()")),
            Program::Ended(code) => Err(PluginError::invalid(format!("{} has ended, with exit code {code}", state.command))),
            Program::Running => {
                drop(state);
                self.running.lock().unwrap().clone().ok_or_else(|| PluginError::invalid("nothing runs in this terminal"))
            }
        }
    }

    pub fn resize(&self, columns: Option<u16>, rows: Option<u16>) -> Result<()> {
        let mut size = self.size.lock().unwrap();
        let next = Size { columns: columns.unwrap_or(size.columns), rows: rows.unwrap_or(size.rows) };
        checked(next)?;
        *size = next;
        {
            let mut state = self.state();
            state.screen.resize(next.columns.into(), next.rows.into());
            if let Some(film) = &mut state.film {
                film.resize(next.columns.into(), next.rows.into());
            }
        }
        if let Some(program) = &*self.running.lock().unwrap() {
            program.pty.resize(next).map_err(PluginError::internal)?;
        }
        self.shared.changed.send_replace(());
        Ok(())
    }

    pub fn signal(&self, name: &str) -> Result<()> {
        self.running()?.pty.signal(name)
    }

    /// Waits until `check` has an answer. Until then it says why not, which the error after `limit` repeats.
    pub async fn until<T>(&self, limit: Duration, mut check: impl FnMut(&State) -> Result<Outcome<T>>) -> Result<T> {
        let deadline = Instant::now() + limit;
        let mut changes = self.shared.changed.subscribe();
        let mut drawing_since = None;
        let mut waiting_since = None;
        let waited = |since: Option<Instant>, kind: &str, detail: Option<&str>| {
            if let Some(since) = since {
                phases::note(kind, detail.map(ToOwned::to_owned), since, since.elapsed());
            }
        };
        loop {
            changes.borrow_and_update();
            let is_drawing = self.state().screen.modes.is_drawing;
            let patience = if is_drawing {
                (*drawing_since.get_or_insert_with(Instant::now) + LONGEST_DRAWING).min(deadline)
            } else {
                drawing_since = None;
                deadline
            };
            let is_over = Instant::now() >= deadline;
            if !is_drawing || Instant::now() >= patience {
                match check(&self.state())? {
                    Ok(value) => {
                        waited(waiting_since, phases::CONDITION, None);
                        return Ok(value);
                    }
                    Err(reason) if is_over => {
                        waited(waiting_since, phases::LIMIT, Some(phases::CONDITION));
                        return Err(PluginError::timeout(reason));
                    }
                    Err(_) => {}
                }
            }
            waiting_since.get_or_insert_with(Instant::now);
            let next = if Instant::now() < patience { patience } else { deadline };
            let _ = timeout_at(next, changes.changed()).await;
        }
    }

    pub fn film(&self) {
        self.state().film = Some(Film::new());
    }

    /// Writes what was filmed to `to` with two extensions, and answers the one to look at.
    pub async fn end_film(&self, to: Option<&Path>) -> Result<Option<PathBuf>> {
        let film = self.state().film.take();
        let (Some(film), Some(to)) = (film.filter(|film| !film.is_empty()), to.map(Path::to_owned)) else { return Ok(None) };
        let save = move || {
            film.save_cast(&to.with_extension("cast"))?;
            let path = to.with_extension("gif");
            film.save_gif(&path).map(|()| Some(path))
        };
        tokio::task::spawn_blocking(save).await.map_err(PluginError::internal)?.map_err(PluginError::internal)
    }

    /// A PNG of the screen, or of what the last command printed that ran without one.
    pub async fn picture(&self) -> Result<Vec<u8>> {
        const LETTERS: f32 = 28.0;
        let screen = {
            let state = self.state();
            let size = *self.size.lock().unwrap();
            match (state.program, &*self.last_exec.lock().unwrap()) {
                (Program::None, Some((command, _, printed))) => {
                    let mut screen = Screen::new(size.columns.into(), size.rows.into());
                    screen.feed(format!("\x1b[?25l$ {command}\r\n{}", printed.trim_end().replace('\n', "\r\n")).as_bytes());
                    screen
                }
                (Program::None, None) => return Err(PluginError::invalid("nothing ran in this terminal")),
                _ => state.screen.clone(),
            }
        };
        let paint = move || {
            let (columns, rows) = (screen.rows()[0].cells.len(), screen.rows().len());
            Painter::new(LETTERS).paint(&screen, columns, rows).png()
        };
        tokio::task::spawn_blocking(paint).await.map_err(PluginError::internal)?.map_err(PluginError::internal)
    }

    /// Where the project is.
    pub fn directory(&self) -> &Path {
        &self.setup.directory
    }

    pub fn look(&self) -> View {
        let state = self.state();
        if let (Program::None, Some((command, code, printed))) = (state.program, &*self.last_exec.lock().unwrap()) {
            let lines = printed.lines().rev().take(SHOWN_LINES).map(ToOwned::to_owned).collect::<Vec<_>>();
            return View {
                title: format!("{command} (ended with exit code {code})"),
                lines: lines.into_iter().rev().collect(),
                ..View::default()
            };
        }
        let title = match state.program {
            Program::None => "nothing ran in it".to_owned(),
            Program::Running => format!("{} (still running)", state.command),
            Program::Ended(code) => format!("{} (ended with exit code {code})", state.command),
        };
        // What an ordinary command printed may be longer than the screen.
        let mut lines = if state.screen.is_alternate() {
            state.screen.lines()
        } else {
            state.screen.output().lines().map(ToOwned::to_owned).collect()
        };
        lines.drain(..lines.len().saturating_sub(SHOWN_LINES));
        View { title, lines, ..View::default() }
    }

    /// Ends the program, as closing the window of a terminal does.
    pub async fn close(&self) {
        let Some(program) = self.running.lock().unwrap().take() else { return };
        let mut changes = self.shared.changed.subscribe();
        if self.state().program == Program::Running {
            program.pty.hang_up();
            let ended = async { while self.state().program == Program::Running && changes.changed().await.is_ok() {} };
            let _ = timeout(FAREWELL, ended).await;
        }
        // Whatever it left behind.
        program.pty.kill();
    }
}

/// What was looked for, or why it is not there yet.
pub type Outcome<T> = std::result::Result<T, String>;

pub fn cannot_run(line: &Line, error: &std::io::Error) -> PluginError {
    let program = match line {
        Line::Shell(_) => pty::SHELL,
        Line::Program(parts) => &parts[0],
    };
    PluginError::invalid(format!("cannot run {program}: {error}"))
}

fn checked(size: Size) -> Result<()> {
    if size.columns < 2 || size.rows < 2 {
        return Err(PluginError::invalid("a terminal needs at least 2 columns and 2 rows"));
    }
    Ok(())
}

/// Draws what the program prints until it ends.
async fn watch_program(shared: Arc<Shared>, program: Arc<Running>, mut child: Child) {
    let mut buffer = vec![0; 64 * 1024];
    let draw = async |bytes: &[u8]| {
        let replies = {
            let mut state = shared.state();
            state.print(bytes);
            std::mem::take(&mut state.screen.replies)
        };
        shared.changed.send_replace(());
        if !replies.is_empty() {
            let _turn = program.turn.lock().await;
            let _ = program.pty.write(&replies).await;
        }
    };
    let status = loop {
        tokio::select! {
            read = program.pty.read(&mut buffer) => match read {
                Ok(count) if count > 0 => draw(&buffer[..count]).await,
                _ => break child.wait().await,
            },
            status = child.wait() => {
                // Its last words may still be on the way.
                while let Ok(count) = program.pty.read_last(&mut buffer).await && count > 0 {
                    draw(&buffer[..count]).await;
                }
                break status;
            }
        }
    };
    shared.state().program = Program::Ended(status.map_or(-1, pty::code));
    shared.changed.send_replace(());
    // Programs it started in the background may go on printing.
    while let Ok(count) = program.pty.read(&mut buffer).await
        && count > 0
    {
        draw(&buffer[..count]).await;
        if Arc::strong_count(&program) == 1 {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What is said about a text typed into a program that is `ready`.
    async fn types_secret(program: &str) -> bool {
        let env = std::env::vars().collect();
        let terminal = Terminal::new(Setup { directory: std::env::temp_dir(), env, ..Setup::default() }).unwrap();
        let line = command_line(&Value::from(program)).unwrap();
        terminal.run(&line, program.to_owned(), &Options::default()).unwrap();
        let ready = |state: &State| {
            let is_ready = state.screen.lines().iter().any(|line| line.contains("ready"));
            Ok(if is_ready { Ok(()) } else { Err("not ready".into()) })
        };
        terminal.until(Duration::from_secs(60), ready).await.unwrap();
        let typed = terminal.send_text("hunter 2", |_| Ok(b"hunter 2\r".to_vec())).await.unwrap();
        terminal.signal("SIGKILL").unwrap();
        typed.is_secret
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn knows_where_a_password_is_typed() {
        assert!(!types_secret("echo ready& set /p name=").await);
        assert!(types_secret("powershell -NoProfile -Command \"echo ready; Read-Host -AsSecureString\"").await);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn knows_where_a_password_is_typed() {
        assert!(!types_secret("echo ready; read name").await);
        assert!(types_secret("stty -echo; echo ready; read password").await);
        // Programs that take every key by themselves show it, or dots.
        assert!(!types_secret("stty -icanon -echo; echo ready; exec cat").await);
        assert!(types_secret("stty -icanon -echo; echo ready; head -c 1 > /dev/null; echo '********'; sleep 5").await);
    }
}
