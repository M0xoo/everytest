//! What the window shows, and what the presses in it do.

use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet, VecDeque},
    env, fs,
    mem::swap,
    path::{Path, PathBuf},
    sync::{
        Arc,
        mpsc::{Receiver, Sender, channel},
    },
    thread,
    time::{Duration, Instant, SystemTime},
};

use everytest_protocol::event::Event;
use rune::{AppHandle, FileDialogOptions, Image, ImageCache, TextEdit, Tx};

use crate::{
    code::{self, Line},
    model::{Look, Status, Step, Test, about, short},
    pages::Pages,
    past::{End, Folder, Past, Runs},
    recorder::Recording,
    runner::{self, News, Run},
    saves,
    team::Team,
    words,
};

pub struct Source {
    pub text: String,
    pub colours: Vec<Line>,
}

/// What a run says, with its number.
type Numbered = (usize, News);

#[derive(Clone, PartialEq)]
pub enum Goal {
    Test(String),
    File(PathBuf),
    All,
}

/// How much of what is printed is kept.
const MOST_OUTPUT: usize = 1 << 20;

/// What stands beside the screen.
#[derive(Clone, Copy, PartialEq)]
pub enum Panel {
    Steps,
    Code,
    Output,
}

/// What is shown of a run; the rest of the window is the same whatever run that is.
#[derive(Default)]
struct Shows {
    base: PathBuf,
    tests: Vec<Test>,
    sources: HashMap<PathBuf, Source>,
    project: String,
    selected: Option<String>,
    took: Option<f64>,
    problem: Option<String>,
    last_error: String,
    output: String,
    has_failed: bool,
}

/// An earlier run that is open.
pub struct Opened {
    pub past: Past,
    pub is_of_team: bool,
    pub is_loading: bool,
    /// Whoever tells of it stops when this is gone.
    number: Arc<usize>,
    /// What is going on now, for as long as it is not shown.
    now: Shows,
}

pub struct State {
    pub handle: Option<AppHandle<State>>,
    pub images: Option<ImageCache>,
    /// The large pictures shown last.
    pub shown: RefCell<VecDeque<(*const u8, Image)>>,
    pub dark: Option<bool>,

    pub root: Option<PathBuf>,
    /// What the files in events are relative to.
    base: PathBuf,
    pub recent: Vec<PathBuf>,
    pub tests: Vec<Test>,
    pub sources: HashMap<PathBuf, Source>,
    pub project: String,
    pub selected: Option<String>,

    /// The earlier runs of the project, once they are known.
    pub runs: Option<Vec<Past>>,
    pub lists_runs: bool,
    /// How often that was opened or closed.
    lists: u64,
    pub opened: Option<Opened>,
    openings: usize,
    pub team: Team,
    pub pages: Pages,
    pub recording: Option<Recording>,
    keeper: Option<Arc<dyn Runs>>,
    /// What the last run in this window calls itself.
    pub current: Option<String>,

    run: Option<Run>,
    /// Which run it is, to leave out what one that was stopped still says.
    number: usize,
    news: (Sender<Numbered>, Receiver<Numbered>),
    /// What earlier runs tell, with the number they were opened as.
    earlier: (Sender<Numbered>, Receiver<Numbered>),
    pub is_listing: bool,
    began: Instant,
    /// What all of the last run took.
    pub took: Option<f64>,
    pub problem: Option<String>,
    last_error: String,
    /// What was printed, without the colours.
    pub output: String,
    over: SystemTime,
    /// What this window wrote itself.
    wrote: Option<(PathBuf, SystemTime)>,
    is_stale: bool,
    /// Whether the chosen test runs once the tests are listed.
    then_runs: bool,
    /// The file whose test is to be chosen once it is listed.
    wants: Option<PathBuf>,
    has_failed: bool,

    pub find: TextEdit,
    pub closed: HashSet<PathBuf>,
    pub hides_side: bool,
    pub panel: Panel,
    pub widths: [f32; 2],
    pub reruns: bool,
    pub picks: bool,
    pub is_choosing: bool,
    pub pointed: Option<usize>,
    pub picked: Option<usize>,
    pub copied: Option<&'static str>,
    /// Where the playhead stands; it goes along with the test as long as nobody moved it.
    pub at: Option<f64>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            handle: None,
            images: None,
            shown: RefCell::default(),
            dark: None,
            root: None,
            base: PathBuf::new(),
            recent: Vec::new(),
            tests: Vec::new(),
            sources: HashMap::new(),
            project: String::new(),
            selected: None,
            runs: None,
            lists_runs: false,
            lists: 0,
            opened: None,
            openings: 0,
            team: Team::default(),
            pages: Pages::default(),
            recording: None,
            keeper: None,
            current: None,
            run: None,
            number: 0,
            news: channel(),
            earlier: channel(),
            is_listing: false,
            began: Instant::now(),
            took: None,
            problem: None,
            last_error: String::new(),
            output: String::new(),
            over: SystemTime::UNIX_EPOCH,
            wrote: None,
            is_stale: false,
            then_runs: false,
            wants: None,
            has_failed: false,
            find: TextEdit::new(""),
            closed: HashSet::new(),
            hides_side: false,
            panel: Panel::Steps,
            widths: [404.0, 620.0],
            reruns: false,
            picks: false,
            is_choosing: false,
            pointed: None,
            picked: None,
            copied: None,
            at: None,
        }
    }
}

/// Where the folders that were open are noted.
pub fn notes() -> Option<PathBuf> {
    let home = env::home_dir()?;
    let folder = if cfg!(target_os = "macos") {
        home.join("Library/Application Support")
    } else if cfg!(windows) {
        home.join("AppData/Roaming")
    } else {
        home.join(".config")
    };
    Some(folder.join("EveryTest Studio/folders.json"))
}

/// Makes the files in `event` those of this computer.
fn place(event: &mut Event, base: &Path) {
    let place = |file: &mut PathBuf| *file = base.join(&*file);
    match event {
        Event::Found { tests } => tests.iter_mut().for_each(|test| place(&mut test.file)),
        Event::StepBegan { file, .. } => file.iter_mut().for_each(place),
        Event::Ended { errors, .. } => errors.iter_mut().filter_map(|error| error.file.as_mut()).for_each(place),
        _ => {}
    }
}

impl State {
    // --- folders ---

    pub fn remember(&mut self) {
        let noted = notes().and_then(|file| fs::read(file).ok());
        let noted: Vec<PathBuf> = noted.and_then(|noted| serde_json::from_slice(&noted).ok()).unwrap_or_default();
        self.recent = noted.into_iter().filter(|folder| folder.is_dir()).collect();
    }

    pub fn open(&mut self, root: PathBuf) {
        self.recording = None;
        self.show_mine();
        self.back_to_now();
        self.stop();
        (self.runs, self.lists_runs, self.current) = (None, false, None);
        self.keeper = Some(Arc::new(Folder::of(&root)));
        self.recent.retain(|folder| *folder != root);
        self.recent.insert(0, root.clone());
        self.recent.truncate(8);
        if self.handle.is_some()
            && let Some(file) = notes()
            && let Some(folder) = file.parent()
        {
            let _ = fs::create_dir_all(folder);
            let _ = fs::write(&file, serde_json::to_vec(&self.recent).unwrap_or_default());
        }
        (self.tests, self.selected, self.took) = (Vec::new(), None, None);
        self.sources.clear();
        self.closed.clear();
        self.project.clear();
        self.forget_place();
        if let Some(handle) = self.handle.clone() {
            saves::watch(&root, move |saved| {
                let root = saved.root.clone();
                handle.update(move |state: &mut State, _| {
                    if state.root.as_ref() == Some(&root) {
                        state.saved(&saved.files);
                    }
                });
            });
        }
        self.root = Some(root);
        self.list();
        // The plugins with pages are programs of their own, and tests start them themselves.
        if self.handle.is_some() {
            self.start_pages();
        }
    }

    /// The folder of the project that is open, where its config is.
    pub fn project_folder(&self) -> Option<&Path> {
        let base = Some(&*self.base).filter(|base| !base.as_os_str().is_empty());
        base.or(self.root.as_deref())
    }

    pub fn ask_for_folder(&mut self, tx: &mut Tx) {
        let options = FileDialogOptions { title: "Open a folder with tests".into(), ..Default::default() };
        tx.open_folder(options, |state: &mut State, answer, _| {
            if let Ok(Some(folder)) = answer {
                state.open(folder);
            }
        });
    }

    /// Files changed, at these times, or are gone.
    fn saved(&mut self, files: &[(PathBuf, Option<SystemTime>)]) {
        // A run would close the page that is being recorded.
        if self.recording.is_some() {
            return;
        }
        let is_test = |state: &State, file: &Path| {
            let tests = state.opened.as_ref().map_or(&state.tests, |opened| &opened.now.tests);
            tests.iter().any(|test| test.listed.file == file)
        };
        let mine = self.wrote.clone();
        let files = files.iter().filter(|(file, at)| mine.as_ref().is_none_or(|(own, then)| own != file || Some(*then) != *at));
        // Tests write files too; those are no reason to run them again.
        let own = |at: &Option<SystemTime>| self.run.is_none() && at.is_some_and(|at| at > self.over);
        let files: Vec<_> = files.filter(|(file, at)| own(at) || is_test(self, file)).map(|(file, _)| file.clone()).collect();
        if files.is_empty() {
            return;
        }
        self.in_the_present(|state| {
            for file in &files {
                state.sources.remove(file);
            }
            state.load_source();
            if state.run.is_some() {
                state.is_stale = true;
            } else {
                state.catch_up();
            }
        });
    }

    fn catch_up(&mut self) {
        self.is_stale = false;
        // The lines of the tests may be others now.
        self.list();
        self.then_runs = self.reruns;
    }

    // --- earlier runs ---

    /// What a file is called in the project.
    pub fn name_of(&self, file: &Path) -> String {
        file.strip_prefix(&self.base).unwrap_or(file).to_string_lossy().replace('\\', "/")
    }

    fn swap(&mut self, shows: &mut Shows) {
        swap(&mut self.base, &mut shows.base);
        swap(&mut self.tests, &mut shows.tests);
        swap(&mut self.sources, &mut shows.sources);
        swap(&mut self.project, &mut shows.project);
        swap(&mut self.selected, &mut shows.selected);
        swap(&mut self.took, &mut shows.took);
        swap(&mut self.problem, &mut shows.problem);
        swap(&mut self.last_error, &mut shows.last_error);
        swap(&mut self.output, &mut shows.output);
        swap(&mut self.has_failed, &mut shows.has_failed);
    }

    /// Does something about what goes on now, whatever run is shown.
    fn in_the_present(&mut self, act: impl FnOnce(&mut Self)) {
        let Some(mut opened) = self.opened.take() else { return act(self) };
        self.swap(&mut opened.now);
        act(self);
        self.swap(&mut opened.now);
        self.opened = Some(opened);
    }

    pub fn toggle_runs(&mut self) {
        self.lists_runs = !self.lists_runs;
        self.lists += 1;
        if self.lists_runs {
            self.find_runs();
            self.follow_runs();
        }
    }

    /// Looks again from time to time for as long as the list is open, as runs begin and end elsewhere too.
    fn follow_runs(&self) {
        let (Some(handle), list) = (self.handle.clone(), self.lists) else { return };
        thread::spawn(move || {
            loop {
                thread::sleep(Duration::from_secs(2));
                let (tell, goes_on) = channel();
                handle.update(move |state: &mut State, _| {
                    let is_open = state.lists_runs && state.lists == list;
                    if is_open {
                        state.find_runs();
                    }
                    let _ = tell.send(is_open);
                });
                if goes_on.recv() != Ok(true) {
                    return;
                }
            }
        });
    }

    /// Looks for earlier runs, which takes a moment when there are many.
    fn find_runs(&mut self) {
        let (Some(keeper), Some(root)) = (self.keeper.clone(), self.root.clone()) else { return };
        let Some(handle) = self.handle.clone() else {
            self.runs = Some(keeper.list());
            return;
        };
        thread::spawn(move || {
            let runs = keeper.list();
            handle.update(move |state: &mut State, _| {
                if state.root.as_ref() == Some(&root) {
                    state.runs = Some(runs);
                }
            });
        });
    }

    /// Shows an earlier run in place of what goes on now.
    pub fn open_run(&mut self, past: Past) {
        self.lists_runs = false;
        let is_shown = self.opened.as_ref().is_some_and(|opened| opened.past.id == past.id);
        if let Some(keeper) = self.keeper.clone().filter(|_| !is_shown) {
            self.open_from(keeper, past, false);
        }
    }

    pub fn open_from(&mut self, keeper: Arc<dyn Runs>, past: Past, is_of_team: bool) {
        self.back_to_now();
        if self.current.as_ref() == Some(&past.run) {
            return;
        }
        self.forget_place();
        let mut now = Shows::default();
        self.swap(&mut now);
        self.selected.clone_from(&now.selected);
        self.project.clone_from(&now.project);
        self.base = self.root.clone().unwrap_or_default();
        let (id, goes_on) = (past.id.clone(), past.end == End::Running);
        self.openings += 1;
        let number = Arc::new(self.openings);
        let is_wanted = Arc::downgrade(&number);
        self.opened = Some(Opened { past, is_of_team, is_loading: true, number, now });
        let (told, handle) = (self.earlier.0.clone(), self.handle.clone());
        thread::spawn(move || {
            let last = Cell::new(Instant::now());
            keeper.tell(&id, &|news| {
                let Some(number) = is_wanted.upgrade() else { return false };
                // All of a long run comes at once, and is not to be drawn event by event.
                let is_due = goes_on || matches!(news, News::Over { .. }) || last.get().elapsed() > Duration::from_millis(50);
                let _ = told.send((*number, news));
                if let Some(handle) = handle.as_ref().filter(|_| is_due) {
                    last.set(Instant::now());
                    handle.update(|state: &mut State, _| state.listen());
                }
                true
            });
        });
    }

    pub fn leave_run(&mut self) {
        if self.opened.as_ref().is_some_and(|opened| opened.is_of_team) { self.show_team() } else { self.back_to_now() }
    }

    pub fn back_to_now(&mut self) {
        if let Some(mut opened) = self.opened.take() {
            self.swap(&mut opened.now);
            self.forget_place();
            self.load_source();
        }
    }

    /// Takes in what an earlier run tells.
    fn recall(&mut self, news: News) {
        match news {
            News::Happened(event) => match *event {
                Event::Run(_) => {}
                Event::Finished { duration, .. } => self.took = Some(duration),
                event => self.happened(event),
            },
            News::Over { said, .. } => {
                self.problem = Some(said.trim().to_owned()).filter(|said| !said.is_empty() && !self.has_failed);
                self.settle_tests();
                if let Some(opened) = &mut self.opened {
                    opened.is_loading = false;
                }
            }
        }
    }

    // --- running ---

    fn launch(&mut self, arguments: &[String]) {
        self.run = None;
        self.number += 1;
        self.problem = None;
        self.last_error.clear();
        self.output.clear();
        (self.then_runs, self.has_failed) = (false, false);
        self.began = Instant::now();
        let Some(root) = self.root.clone() else { return };
        let (number, news, handle) = (self.number, self.news.0.clone(), self.handle.clone());
        self.run = Some(runner::start(&root, arguments, move |said| {
            let _ = news.send((number, said));
            if let Some(handle) = &handle {
                handle.update(|state: &mut State, _| state.listen());
            }
        }));
        if let Some(handle) = self.handle.clone().filter(|_| !self.is_listing) {
            // The time line grows while nothing else happens.
            thread::spawn(move || {
                loop {
                    thread::sleep(Duration::from_millis(100));
                    let (tell, goes_on) = channel();
                    handle.update(move |state: &mut State, _| {
                        let _ = tell.send(state.number == number && state.run.is_some());
                    });
                    if goes_on.recv() != Ok(true) {
                        break;
                    }
                }
            });
        }
    }

    pub fn list(&mut self) {
        self.is_listing = true;
        // In a process of its own, since a test may wait in the session.
        self.launch(&["--list".into(), "--no-session".into()]);
    }

    pub fn start(&mut self, goal: &Goal) {
        self.back_to_now();
        let is_meant = |test: &Test| match goal {
            Goal::Test(id) => test.listed.id == *id,
            Goal::File(file) => test.listed.file == *file && test.listed.project == self.project,
            Goal::All => test.listed.project == self.project,
        };
        let mut filter = None;
        let project = self.project.clone();
        for at in 0..self.tests.len() {
            if is_meant(&self.tests[at]) {
                let test = &mut self.tests[at];
                let file = test.listed.file.display().to_string();
                filter = match goal {
                    Goal::Test(_) => Some(format!("{file}:{}", test.listed.line)),
                    Goal::File(_) => Some(file),
                    Goal::All => None,
                };
                test.status = Status::Waiting;
            }
        }
        self.is_listing = false;
        self.took = None;
        self.forget_place();
        let mut arguments = vec!["--continue=always".to_owned()];
        if !project.is_empty() {
            arguments.push(format!("--project={project}"));
        }
        arguments.extend(filter);
        self.launch(&arguments);
    }

    pub fn start_selected(&mut self) {
        if !self.can_run_again() {
            return;
        }
        let Some(test) = self.selected.clone() else { return };
        self.back_to_now();
        self.select(&test);
        self.start(&Goal::Test(test));
    }

    /// Whether the selected test, which may be one of an earlier run, is still in the project.
    pub fn can_run_again(&self) -> bool {
        let tests = self.opened.as_ref().map_or(&self.tests, |opened| &opened.now.tests);
        tests.iter().any(|known| self.selected.as_ref() == Some(&known.listed.id))
    }

    /// Opens the test that was just written to `file`, and runs it.
    pub fn show_new(&mut self, file: &Path) {
        let at = fs::metadata(file).and_then(|file| file.modified());
        self.wrote = at.ok().map(|at| (file.to_owned(), at));
        self.list();
        (self.then_runs, self.wants) = (true, Some(file.to_owned()));
    }

    pub fn stop(&mut self) {
        self.run = None;
        self.number += 1;
        self.over = SystemTime::now();
        self.in_the_present(Self::settle);
    }

    pub fn is_running(&self) -> bool {
        self.run.is_some() && !self.is_listing
    }

    fn settle(&mut self) {
        self.is_listing = false;
        self.settle_tests();
    }

    fn settle_tests(&mut self) {
        for test in &mut self.tests {
            test.status = match test.status {
                Status::Waiting => Status::New,
                Status::Running => Status::Stopped,
                other => other,
            };
        }
    }

    /// How far the test has got, for one that is running.
    pub fn now(&self, test: &Test) -> f64 {
        if test.status != Status::Running {
            return test.duration;
        }
        test.heard.map_or(test.duration, |heard| test.duration.max(test.lead + heard.elapsed().as_secs_f64() * 1000.0))
    }

    /// Takes in what the engine has said since.
    pub fn listen(&mut self) {
        while let Ok((number, news)) = self.news.1.try_recv() {
            if number == self.number {
                self.in_the_present(|state| state.hear(news));
            }
        }
        while let Ok((number, news)) = self.earlier.1.try_recv() {
            if self.opened.as_ref().is_some_and(|opened| *opened.number == number) {
                self.recall(news);
            }
        }
    }

    /// Waits until the earlier run that is open is there.
    pub fn wait_for_opened(&mut self) {
        while self.opened.as_ref().is_some_and(|opened| opened.is_loading) {
            let Ok((number, news)) = self.earlier.1.recv() else { return };
            if self.opened.as_ref().is_some_and(|opened| *opened.number == number) {
                self.recall(news);
            }
        }
    }

    /// Waits for the run to end.
    pub fn wait(&mut self) {
        while self.run.is_some() {
            let Ok((number, news)) = self.news.1.recv() else { return };
            if number == self.number {
                self.in_the_present(|state| state.hear(news));
            }
        }
    }

    pub fn hear(&mut self, news: News) {
        match news {
            News::Happened(event) => self.happened(*event),
            News::Over { is_ok, said } => {
                self.run = None;
                self.over = SystemTime::now();
                if !is_ok && !self.has_failed {
                    let said = if said.trim().is_empty() { std::mem::take(&mut self.last_error) } else { said };
                    self.problem = Some(said.trim().to_owned()).filter(|said| !said.is_empty());
                }
                if !self.is_listing {
                    self.took = Some(self.began.elapsed().as_secs_f64() * 1000.0);
                }
                self.settle();
                if self.lists_runs {
                    self.find_runs();
                }
                if self.is_stale {
                    self.catch_up();
                } else if self.then_runs && is_ok {
                    self.start_selected();
                }
            }
        }
    }

    fn happened(&mut self, mut event: Event) {
        place(&mut event, &self.base);
        match event {
            Event::Run(run) => {
                self.base = run.root;
                if !self.is_listing {
                    self.current = Some(run.id);
                }
            }
            Event::Found { tests } => {
                if self.is_listing {
                    let mut known = std::mem::take(&mut self.tests);
                    for listed in tests {
                        let test = known.iter().position(|test| test.listed.id == listed.id).map(|at| known.swap_remove(at));
                        let mut test = test.unwrap_or_else(|| Test::new(listed.clone()));
                        test.listed = listed;
                        self.tests.push(test);
                    }
                    self.choose_something();
                    return;
                }
                for listed in tests {
                    match self.tests.iter_mut().find(|test| test.listed.id == listed.id) {
                        Some(test) => {
                            test.listed = listed;
                            test.status = Status::Waiting;
                        }
                        None => {
                            let mut test = Test::new(listed);
                            test.status = Status::Waiting;
                            self.tests.push(test);
                        }
                    }
                }
                self.choose_something();
            }
            Event::Printed { text, is_error, .. } => {
                self.output += &words::uncoloured(&text);
                if self.output.len() > MOST_OUTPUT {
                    let half = self.output.len() - MOST_OUTPUT / 2;
                    let rest =
                        self.output.as_bytes()[half..].iter().position(|byte| *byte == b'\n').map_or(half, |at| half + at + 1);
                    self.output = self.output.get(rest..).unwrap_or_default().to_owned();
                }
                if is_error {
                    self.last_error += &text;
                }
            }
            event => {
                self.has_failed |= Status::after(&event) == Some(Status::Failed);
                let is_new = matches!(event, Event::Began { .. } | Event::Seen { .. });
                if is_new && about(&event) == self.selected.as_deref() {
                    (self.pointed, self.picked, self.picks) = (None, None, false);
                }
                // One that someone else runs began before it was opened.
                let since = match (&event, &self.opened) {
                    (Event::Began { at, carries_on: false, .. }, Some(opened)) => opened.past.since(*at),
                    _ => None,
                };
                let test = about(&event).and_then(|id| self.tests.iter_mut().find(|test| test.listed.id == id));
                if let Some(test) = test {
                    test.hear(event);
                    if since.is_some() {
                        test.heard = since;
                    }
                }
            }
        }
    }

    fn choose_something(&mut self) {
        if let Some(file) = self.wants.take()
            && let Some(test) = self.tests.iter().find(|test| test.listed.file == file)
        {
            (self.project, self.selected) = (test.listed.project.clone(), Some(test.listed.id.clone()));
            self.forget_place();
        }
        if !self.tests.iter().any(|test| test.listed.project == self.project) {
            self.project = self.tests.first().map_or_else(String::new, |test| test.listed.project.clone());
        }
        if self.selected().is_none() {
            self.selected = self.tests.iter().find(|test| test.listed.project == self.project).map(|test| test.listed.id.clone());
        }
        self.load_source();
    }

    // --- what is shown ---

    pub fn selected(&self) -> Option<&Test> {
        let id = self.selected.as_ref()?;
        self.tests.iter().find(|test| test.listed.id == *id)
    }

    fn forget_place(&mut self) {
        (self.at, self.pointed, self.picked, self.copied, self.picks) = (None, None, None, None, false);
    }

    pub fn select(&mut self, id: &str) {
        if self.selected.as_deref() != Some(id) {
            self.forget_place();
        }
        self.selected = Some(id.to_owned());
        if self.selected().is_some_and(|test| matches!(test.status, Status::Passed | Status::Failed | Status::Aside)) {
            self.problem = None;
        }
        self.load_source();
    }

    pub fn choose_project(&mut self, project: &str) {
        project.clone_into(&mut self.project);
        self.is_choosing = false;
        let alike = self.selected().map(|test| (test.listed.file.clone(), test.listed.line, test.listed.titles.clone()));
        let same = |test: &&Test| {
            test.listed.project == project
                && alike.as_ref().is_some_and(|(file, line, titles)| {
                    test.listed.file == *file && test.listed.line == *line && test.listed.titles == *titles
                })
        };
        self.selected = self.tests.iter().find(same).map(|test| test.listed.id.clone());
        self.forget_place();
        self.choose_something();
    }

    /// The tests of the project that the search leaves, by file.
    pub fn found(&self) -> Vec<(&Path, Vec<&Test>)> {
        let wanted = self.find.text.trim().to_lowercase();
        let mut files: Vec<(&Path, Vec<&Test>)> = Vec::new();
        for test in self.tests.iter().filter(|test| test.listed.project == self.project) {
            let said = format!("{} {}", test.listed.file.display(), test.listed.titles.join(" ")).to_lowercase();
            if !wanted.split_whitespace().all(|word| said.contains(word)) {
                continue;
            }
            match files.iter_mut().find(|(file, _)| *file == test.listed.file) {
                Some((_, tests)) => tests.push(test),
                None => files.push((&test.listed.file, vec![test])),
            }
        }
        files
    }

    pub fn step_through(&mut self, by: isize) {
        let shown: Vec<_> = self.found().into_iter().filter(|(file, _)| !self.closed.contains(*file)).collect();
        let shown: Vec<_> = shown.into_iter().flat_map(|(_, tests)| tests).map(|test| test.listed.id.clone()).collect();
        let at = shown.iter().position(|id| self.selected.as_ref() == Some(id));
        let next = at.map_or(0, |at| at.saturating_add_signed(by).min(shown.len().saturating_sub(1)));
        if let Some(id) = shown.get(next) {
            self.select(&id.clone());
        }
    }

    /// Moves the playhead to the end of the step before or after.
    pub fn step_by(&mut self, by: isize) {
        let Some(test) = self.selected().filter(|test| !test.steps.is_empty()) else { return };
        let now = self.now(test);
        let ends: Vec<_> = test.steps.iter().map(|step| test.after(step, now)).collect();
        let at = self.at.unwrap_or(now);
        let next = if by < 0 { ends.iter().rfind(|end| **end < at - 0.05) } else { ends.iter().find(|end| **end > at + 0.05) };
        self.at = Some(*next.unwrap_or(if by < 0 { &ends[0] } else { &now }));
    }

    pub fn load_source(&mut self) {
        let Some(file) = self.selected().map(|test| test.listed.file.clone()) else { return };
        if self.sources.contains_key(&file) {
            return;
        }
        let text = match (&self.opened, &self.keeper, &self.root) {
            (Some(opened), ..) if opened.is_of_team => None,
            (Some(opened), Some(keeper), Some(root)) => keeper.source(&opened.past.id, short(&file, root)),
            _ => fs::read_to_string(&file).ok(),
        };
        if let Some(text) = text {
            let colours = code::colour(&text);
            self.sources.insert(file, Source { text, colours });
        }
    }

    pub fn line_of(&self, test: &Test, line: Option<u32>) -> Option<&str> {
        self.sources.get(&test.listed.file)?.text.lines().nth(line?.checked_sub(1)? as usize)
    }

    pub fn plain(&self, test: &Test, step: &Step) -> String {
        words::plain(&step.title, self.line_of(test, step.line))
    }

    /// The element that the failed step may have meant: the picked one, or else the closest.
    pub fn suggested(&self, test: &Test) -> Option<(Option<usize>, String)> {
        let seen = test.seen.as_ref()?;
        if let Some(picked) = self.picked {
            return Some((Some(picked), seen.lines.get(picked)?.clone()));
        }
        test.failed_step()?;
        let closest = seen.similar.first()?;
        Some((seen.lines.iter().position(|line| line.trim() == closest.trim()), closest.clone()))
    }

    pub fn fix(&self, test: &Test) -> Option<words::Fix> {
        let step = test.failed_step().filter(|_| test.status.is_bad())?;
        let (at, line) = self.suggested(test)?;
        let source = &self.sources.get(&test.listed.file)?.text;
        // What is mended is the file as it is now.
        if self.opened.is_some() && fs::read_to_string(&test.listed.file).ok().as_ref() != Some(source) {
            return None;
        }
        let new = words::locate(&line, at, test.seen.as_ref()?)?;
        let (role, name) = words::element(&line);
        let fix = words::fix(&step.title, source, step.line?, &new, &name.unwrap_or_else(|| role.to_owned()))?;
        (fix.old != fix.new).then_some(fix)
    }

    pub fn use_fix(&mut self) {
        let Some((file, fix)) = self.selected().and_then(|test| Some((test.listed.file.clone(), self.fix(test)?))) else {
            return;
        };
        if let Some(test) = self.selected.clone().filter(|_| self.opened.is_some()) {
            self.back_to_now();
            self.select(&test);
        }
        let Ok(mut text) = fs::read_to_string(&file) else { return };
        if text.get(fix.at.clone()) != Some(&fix.old) {
            self.sources.remove(&file);
            self.load_source();
            return;
        }
        text.replace_range(fix.at, &fix.new);
        if let Err(error) = fs::write(&file, text) {
            self.problem = Some(format!("{}: {error}", file.display()));
            return;
        }
        let at = fs::metadata(&file).and_then(|file| file.modified());
        self.wrote = at.ok().map(|at| (file.clone(), at));
        self.sources.remove(&file);
        self.load_source();
        self.start_selected();
    }

    pub fn pick(&mut self, tx: &mut Tx) {
        let Some(at) = self.pointed else { return };
        let Some(seen) = self.selected().and_then(|test| test.seen.as_ref()) else { return };
        let found = seen.lines.get(at).and_then(|line| words::locate(line, Some(at), seen));
        self.copied = found.is_some().then_some("locator");
        if let Some(found) = found {
            tx.copy(found);
        }
        (self.picked, self.picks, self.pointed) = (Some(at), false, None);
    }

    pub fn toggle_picks(&mut self) {
        self.picks = !self.picks;
        (self.pointed, self.at) = (None, None);
    }

    /// All that an agent needs to go on from here.
    pub fn for_agent(&self) -> Option<String> {
        let test = self.selected()?;
        let root = self.root.as_deref().unwrap_or(Path::new(""));
        let file = short(&test.listed.file, root).display();
        let mut said = format!("The test \"{}\" in {file}:{} fails.\n", test.listed.titles.join(" › "), test.listed.line);
        for error in &test.errors {
            said += &format!("\n{}\n", error.message.trim());
            if let (Some(file), Some(line)) = (&error.file, error.line) {
                let code = self.line_of(test, test.line_of(error)).unwrap_or_default().trim();
                said += &format!("at {}:{line} {code}\n", short(file, root).display());
            }
        }
        said += "\nSteps:\n";
        for step in &test.steps {
            let mark = if step.error.is_some() { "✗" } else { "✓" };
            said += &format!("{mark} {} {}\n", step.title, words::time(step.duration.unwrap_or_default()));
        }
        if let Some(seen) = &test.seen {
            said += &format!(
                "\nOn the screen then: {} {}\n{}\n",
                seen.title,
                seen.url.as_deref().unwrap_or_default(),
                seen.lines.join("\n")
            );
            if !seen.similar.is_empty() {
                said += &format!("\nThe closest: {}\n", seen.similar.join(", "));
            }
        }
        for error in &test.page_errors {
            said += &format!("\nAn error in the page: {error}\n");
        }
        said += &format!("\nRun it again: everytest check {file}:{}\n", test.listed.line);
        Some(said)
    }

    pub fn copy_for_agent(&mut self, tx: &mut Tx) {
        if let Some(said) = self.for_agent() {
            tx.copy(said);
            self.copied = Some("agent");
        }
    }

    /// The large picture of a frame, once it is there.
    pub fn large(&self, look: &Look) -> Option<Image> {
        let Look::Picture { bytes, .. } = look else { return None };
        let id = Arc::as_ptr(bytes).cast::<u8>();
        let mut shown = self.shown.borrow_mut();
        if let Some((_, image)) = shown.iter().find(|(known, _)| *known == id) {
            return Some(image.clone());
        }
        let image = self.images.as_ref()?.load(Arc::clone(bytes));
        shown.push_back((id, image.clone()));
        if shown.len() > 6 {
            shown.pop_front();
        }
        Some(image)
    }

    pub fn has_pictures(&self) -> bool {
        let is_done = |image: &Image| image.is_ready() || image.error().is_some();
        let small = self.tests.iter().flat_map(|test| &test.frames).filter_map(|frame| match &frame.look {
            Look::Picture { small, .. } => small.get(),
            Look::Text(_) => None,
        });
        self.shown.borrow().iter().map(|(_, image)| image).chain(small).all(is_done)
    }

    pub fn small(&self, look: &Look) -> Option<Image> {
        let Look::Picture { bytes, small, .. } = look else { return None };
        let images = self.images.as_ref()?;
        Some(small.get_or_init(|| images.load_scaled(Arc::clone(bytes), 60.0, 2.0)).clone())
    }
}
