//! The runs of a team, as its server tells them.

use std::{
    cell::RefCell,
    collections::{BTreeSet, HashMap},
    env, fs,
    path::PathBuf,
    sync::{Arc, mpsc::channel},
    thread,
    time::Duration,
};

use everytest_protocol::{
    event::{Event, Listed, Shown},
    studio::{self, Subject},
};
use rune::{TextEdit, Tx};

use crate::{
    history::History,
    model::Look,
    past::{self, End, Past},
    runner::News,
    server::{self, Account, Fix, Fixes, Kind, Only, Problem, Run, Server},
    state::State,
    words,
};

#[derive(Clone, Copy, Default, PartialEq)]
pub enum Page {
    #[default]
    Runs,
    Fixes,
    Tests,
    /// One that a plugin adds.
    Plugin,
}

/// What a list to choose from is about.
#[derive(Clone, Copy, PartialEq)]
pub enum Menu {
    Branch,
    Result,
}

/// Somewhere this person is signed in.
#[derive(Clone)]
pub struct Place {
    pub server: Server,
    pub account: Account,
}

#[derive(Default)]
pub struct Team {
    pub is_shown: bool,
    pub page: Page,
    pub menu: Option<Menu>,
    pub find: TextEdit,
    /// Missing until it is known.
    pub places: Option<Vec<Place>>,
    pub place: usize,
    pub runs: Vec<Run>,
    /// Whether there are older ones.
    pub more: bool,
    /// Whether an answer about what is chosen now has come.
    pub is_known: bool,
    pub fixes: Fixes,
    pub branches: BTreeSet<String>,
    pub only: Only,
    pub problem: Option<Problem>,
    pub story: Option<Story>,
    pub history: History,
    /// Which question the newest is, as answers to others are too late.
    asked: u64,
    is_asking: bool,
    /// How often it was shown.
    shows: u64,
    /// Which story the newest is.
    stories: Arc<usize>,
}

/// What went wrong in a run.
pub struct Story {
    pub run: String,
    /// The same, if it is not among those shown.
    other: Option<Run>,
    pub is_loading: bool,
    pub failures: Vec<Failure>,
    /// The failure that is told; the first one if there is none of that title.
    pub title: Option<String>,
    pub look: Option<Look>,
    pub problem: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Failure {
    pub test: String,
    pub title: String,
    /// The failure in a sentence or two.
    pub said: String,
    pub duration: f64,
    /// What the server calls the last picture of it.
    pub picture: Option<String>,
    /// What plugins are told of it.
    pub about: studio::Test,
}

struct Answer {
    places: Option<Vec<Place>>,
    told: Result<(server::Runs, Option<Fixes>), Problem>,
}

/// Where `everytest login` notes who is signed in.
fn notes() -> Option<PathBuf> {
    let folder = env::var_os("XDG_CONFIG_HOME").filter(|folder| !folder.is_empty()).map(PathBuf::from);
    Some(folder.or_else(|| Some(env::home_dir()?.join(".config")))?.join("everytest/servers.json"))
}

fn places() -> Result<Vec<Place>, Problem> {
    let servers = notes().filter(|file| fs::exists(file).unwrap_or(false)).map_or_else(Vec::new, |file| server::signed_in(&file));
    let mut problem = None;
    let mut places = Vec::new();
    for server in servers {
        match server.accounts() {
            Ok(accounts) => places.extend(accounts.into_iter().map(|account| Place { server: server.clone(), account })),
            Err(why) => problem = Some(why),
        }
    }
    problem.filter(|_| places.is_empty()).map_or(Ok(places), Err)
}

impl Run {
    pub fn is_let_in(&self, only: &Only) -> bool {
        let state = match only.state {
            Some("failed") => self.failed > 0,
            Some("passed") => self.state == server::State::Passed,
            _ => true,
        };
        let by = match only.by {
            Some("person") => self.by.kind == Kind::Person,
            Some("agent") => self.by.kind == Kind::Agent,
            Some("ci") => self.by.kind == Kind::Ci,
            _ => true,
        };
        state
            && by
            && only.project.as_ref().is_none_or(|project| *project == self.project)
            && (only.branch.is_none() || only.branch == self.branch)
    }

    fn is_called(&self, wanted: &str) -> bool {
        let number = self.number.to_string();
        let names = [&*number, &*self.project, &*self.by.name];
        let more = [&self.branch, &self.machine].into_iter().filter_map(|name| name.as_deref());
        names.into_iter().chain(more).any(|name| name.to_lowercase().contains(wanted))
    }

    pub fn past(&self) -> Past {
        let end = match self.state {
            state if state.goes_on() => End::Running,
            server::State::Stopped => End::Stopped { all: self.tests, ran: self.done },
            _ if self.tests == 0 => End::Problem(self.why.clone().unwrap_or_default()),
            _ => End::Finished {
                all: self.tests,
                passed: self.done.saturating_sub(self.failed),
                flaky: self.flaky,
                // Their names are in the events.
                failed: Vec::new(),
                aside: self.aside,
                problem: self.why.clone(),
            },
        };
        Past {
            id: self.id.clone(),
            run: self.id.clone(),
            at: past::time(self.started),
            from: self.by.name.clone(),
            branch: self.branch.clone(),
            end,
        }
    }
}

impl Fix {
    pub fn said(&self) -> String {
        words::failure(self.title.as_deref().unwrap_or_default(), &self.error, self.similar.first().map(String::as_str))
    }
}

impl Team {
    pub fn here(&self) -> Option<&Place> {
        self.places.as_ref()?.get(self.place)
    }

    /// The runs to show.
    pub fn found(&self) -> impl Iterator<Item = &Run> {
        let wanted = self.find.text.trim().to_lowercase();
        self.runs.iter().filter(move |run| run.is_let_in(&self.only) && run.is_called(&wanted))
    }

    pub fn found_fixes(&self) -> impl Iterator<Item = &Fix> {
        let wanted = self.find.text.trim().to_lowercase();
        self.fixes.fixes.iter().filter(move |fix| {
            let mut names = fix.titles.iter().chain([&fix.project]).chain(&fix.branch);
            self.only.project.as_ref().is_none_or(|project| *project == fix.project)
                && names.any(|name| name.to_lowercase().contains(&wanted))
        })
    }

    fn run(&self, id: &str) -> Option<&Run> {
        self.runs.iter().find(|run| run.id == id)
    }

    /// The run that is told about.
    pub fn told(&self) -> Option<&Run> {
        let story = self.story.as_ref()?;
        self.run(&story.run).or(story.other.as_ref())
    }

    /// The run or the failure that is told about.
    pub fn subject(&self) -> Option<Subject> {
        let story = self.story.as_ref().filter(|_| matches!(self.page, Page::Runs | Page::Fixes))?;
        let failure = story.failure();
        // Until it is known what failed.
        let run = self.told().filter(|_| failure.is_some() || !story.is_loading)?;
        Some(Subject {
            run: Some(run.id.clone()),
            project: Some(run.project.clone()),
            commit: run.commit.clone(),
            test: failure.map(|failure| failure.about.clone()),
        })
    }

    fn take_in(&mut self, answer: Answer, before: Option<u64>) {
        self.is_asking = false;
        self.is_known = true;
        if let Some(places) = answer.places {
            self.places = Some(places);
        }
        let (told, fixes) = match answer.told {
            Ok(told) => told,
            Err(problem) => {
                if problem == Problem::SignedOut {
                    // Until somebody signs in again.
                    self.places = None;
                }
                self.problem = Some(problem);
                return;
            }
        };
        self.problem = None;
        self.branches.extend(told.runs.iter().filter_map(|run| run.branch.clone()));
        if let Some(fixes) = fixes {
            self.fixes = fixes;
        }
        let last = told.runs.last().map(|run| run.started);
        if before.is_some() {
            self.runs.extend(told.runs);
            self.more = told.more;
            return;
        }
        // Older ones were asked for page by page, and stay.
        let older = self.runs.split_off(self.runs.partition_point(|run| last.is_none_or(|last| run.started >= last)));
        self.runs = told.runs;
        if told.more && !older.is_empty() {
            self.runs.extend(older);
        } else {
            self.more = told.more;
        }
    }
}

impl Story {
    pub fn is_about(&self, fix: &Fix) -> bool {
        let title = self.title.as_ref().or(self.failure().map(|failure| &failure.title));
        self.run == fix.run && title.is_some_and(|title| fix.titles.contains(title))
    }

    pub fn failure(&self) -> Option<&Failure> {
        let wanted = |failure: &&Failure| self.title.as_ref() == Some(&failure.title);
        self.failures.iter().find(wanted).or(self.failures.first())
    }
}

/// Finds the failures in what a run tells.
#[derive(Default)]
struct Reader {
    tests: HashMap<String, Listed>,
    /// The step that each test does.
    steps: HashMap<(String, u64), String>,
    /// The step in which each test failed first.
    failed: HashMap<String, String>,
    pictures: HashMap<String, String>,
    closest: HashMap<String, String>,
}

impl Reader {
    fn read(&mut self, event: Event) -> Option<Failure> {
        match event {
            Event::Found { tests } => {
                self.tests.extend(tests.into_iter().map(|test| (test.id.clone(), test)));
            }
            Event::Began { test, .. } => {
                self.steps.retain(|(of, _), _| *of != test);
                for known in [&mut self.failed, &mut self.pictures, &mut self.closest] {
                    known.remove(&test);
                }
            }
            Event::StepBegan { test, step, title, .. } => {
                self.steps.insert((test, step), title);
            }
            Event::StepEnded { test, step, title, error, .. } => {
                let title = title.or_else(|| self.steps.get(&(test.clone(), step)).cloned());
                if let (Some(_), Some(title)) = (error, title) {
                    self.failed.entry(test).or_insert(title);
                }
            }
            Event::Screen { test, shows: Shown::File(name), .. } => {
                self.pictures.insert(test, name);
            }
            Event::Seen { test, mut view } if !view.similar.is_empty() => {
                self.closest.insert(test, view.similar.swap_remove(0));
            }
            Event::Ended { test, status, is_failure, is_aside, tries_again, duration, errors, .. } => {
                let has_failed = is_failure.unwrap_or(matches!(&*status, "failed" | "timedOut"));
                if !has_failed || is_aside || tries_again {
                    return None;
                }
                let step = self.failed.get(&test).map_or("", String::as_str);
                let message = errors.first().map_or("", |error| &*error.message);
                let listed = self.tests.get(&test);
                return Some(Failure {
                    title: listed.and_then(|listed| listed.titles.last()).unwrap_or(&test).clone(),
                    about: studio::Test {
                        file: listed.map(|listed| listed.file.to_string_lossy().replace('\\', "/")).unwrap_or_default(),
                        line: listed.map_or(0, |listed| listed.line),
                        titles: listed.map(|listed| listed.titles.clone()).unwrap_or_default(),
                        status: "failed".into(),
                        error: Some(message.to_owned()).filter(|message| !message.is_empty()),
                    },
                    said: words::failure(step, message, self.closest.get(&test).map(String::as_str)),
                    duration,
                    picture: self.pictures.get(&test).cloned(),
                    test,
                });
            }
            _ => {}
        }
        None
    }
}

/// What is told of a run while its events are read.
enum Told {
    Run(Box<Run>),
    Failed(Failure),
    Shown { of: String, bytes: Vec<u8> },
    Over(String),
}

impl State {
    pub fn show_team(&mut self) {
        if self.opened.as_ref().is_some_and(|opened| opened.is_of_team) {
            self.back_to_now();
        }
        (self.lists_runs, self.is_choosing, self.picks) = (false, false, false);
        self.team.is_shown = true;
        self.team.shows += 1;
        self.ask_team(None);
        self.follow_team();
        if self.team.page == Page::Plugin {
            self.ask_page();
        }
    }

    pub fn show_mine(&mut self) {
        self.team.is_shown = false;
        self.team.menu = None;
    }

    /// Changes which runs are shown.
    pub fn limit_team(&mut self, change: impl FnOnce(&mut Only)) {
        change(&mut self.team.only);
        self.team.menu = None;
        self.forget_team();
    }

    pub fn move_to(&mut self, place: usize) {
        self.team.place = place;
        self.team.only = Only::default();
        self.team.fixes = Fixes::default();
        self.team.branches.clear();
        self.team.history = History::default();
        self.forget_team();
    }

    fn forget_team(&mut self) {
        self.team.runs.clear();
        (self.team.more, self.team.is_known, self.team.story) = (false, false, None);
        self.ask_team(None);
    }

    pub fn older_runs(&mut self) {
        let last = self.team.runs.last().map(|run| run.started);
        if last.is_some() {
            self.ask_team(last);
        }
    }

    fn ask_team(&mut self, before: Option<u64>) {
        let team = &mut self.team;
        team.asked += 1;
        team.is_asking = true;
        let (asked, known, at, only) =
            (team.asked, team.places.clone().filter(|places| !places.is_empty()), team.place, team.only.clone());
        let ask = move || {
            let (known, places) = match known {
                Some(known) => (known, None),
                None => match places() {
                    Ok(places) => (places.clone(), Some(places)),
                    Err(problem) => return Answer { places: None, told: Err(problem) },
                },
            };
            let Some(Place { server, account }) = known.get(at) else {
                return Answer { places, told: Ok((server::Runs { runs: Vec::new(), more: false }, None)) };
            };
            let told = server.runs(&account.id, &only, before).and_then(|runs| {
                let fixes = if before.is_none() { Some(server.fixes(&account.id)?) } else { None };
                Ok((runs, fixes))
            });
            Answer { places, told }
        };
        let Some(handle) = self.handle.clone() else {
            self.team_answers(ask(), before);
            return;
        };
        thread::spawn(move || {
            let answer = ask();
            handle.update(move |state: &mut State, _| {
                if state.team.asked == asked {
                    state.team_answers(answer, before);
                }
            });
        });
    }

    fn team_answers(&mut self, answer: Answer, before: Option<u64>) {
        self.team.take_in(answer, before);
        if self.team.story.is_none() {
            self.choose_first();
        }
        self.ask_history();
    }

    pub fn choose_first(&mut self) {
        let first = match self.team.page {
            Page::Tests | Page::Plugin => return,
            Page::Runs => self
                .team
                .found()
                .max_by_key(|run| (run.state.goes_on(), run.failed > 0, run.started))
                .map(|run| (run.id.clone(), None)),
            Page::Fixes => self.team.found_fixes().next().map(|fix| (fix.run.clone(), fix.titles.first().cloned())),
        };
        match first {
            Some((run, title)) => self.choose_run(&run, title),
            None => self.team.story = None,
        }
    }

    /// Goes to the run or the fix after the chosen one, or before it.
    pub fn step_through_team(&mut self, is_down: bool) {
        let story = self.team.story.as_ref();
        let (all, at): (Vec<_>, _) = match self.team.page {
            Page::Tests => return self.step_through_tests(is_down),
            Page::Plugin => return,
            Page::Runs => {
                // As they are shown: those that go on come first.
                let (going_on, over): (Vec<_>, Vec<_>) = self.team.found().partition(|run| run.state.goes_on());
                let all: Vec<_> = going_on.into_iter().chain(over).map(|run| (run.id.clone(), None)).collect();
                let at = all.iter().position(|(run, _)| story.is_some_and(|story| story.run == *run));
                (all, at)
            }
            Page::Fixes => {
                let told = |fix: &Fix| story.is_some_and(|story| story.is_about(fix));
                let at = self.team.found_fixes().position(told);
                (self.team.found_fixes().map(|fix| (fix.run.clone(), fix.titles.first().cloned())).collect(), at)
            }
        };
        let next = match at {
            Some(at) if is_down => at + 1,
            Some(at) => at.saturating_sub(1),
            None => 0,
        };
        if let Some((run, title)) = all.into_iter().nth(next) {
            self.choose_run(&run, title);
        }
    }

    /// Asks again from time to time for as long as the page is open.
    fn follow_team(&self) {
        let (Some(handle), shows) = (self.handle.clone(), self.team.shows) else { return };
        thread::spawn(move || {
            loop {
                thread::sleep(Duration::from_secs(3));
                let (tell, goes_on) = channel();
                handle.update(move |state: &mut State, _| {
                    let is_shown = state.team.is_shown && state.team.shows == shows;
                    if is_shown && !state.team.is_asking {
                        state.ask_team(None);
                    }
                    let _ = tell.send(is_shown);
                });
                if goes_on.recv() != Ok(true) {
                    return;
                }
            }
        });
    }

    /// Tells what went wrong in a run, in the test called `title` if it is given.
    pub fn choose_run(&mut self, id: &str, title: Option<String>) {
        if self.team.story.as_ref().is_some_and(|story| story.run == id) {
            if title.is_some() {
                self.tell_failure(title);
            }
            return;
        }
        self.copied = None;
        self.team.stories = Arc::new(*self.team.stories + 1);
        // A fix may be about a run that is not among those shown.
        let known = self.team.run(id);
        let has_more = known.is_none_or(|run| run.failed > 0 || run.state.goes_on());
        let is_other = known.is_none();
        self.team.story = Some(Story {
            run: id.to_owned(),
            other: None,
            is_loading: has_more,
            failures: Vec::new(),
            title,
            look: None,
            problem: None,
        });
        let Some(server) = self.team.here().map(|place| place.server.clone()).filter(|_| has_more) else { return };
        let is_wanted = Arc::downgrade(&self.team.stories);
        let id = id.to_owned();
        let read = move |tell: &dyn Fn(Told)| {
            if is_other && let Ok(run) = server.run(&id) {
                tell(Told::Run(Box::new(run)));
            }
            let reader = RefCell::new(Reader::default());
            server.hear(&id, &|news| {
                if is_wanted.upgrade().is_none() {
                    return false;
                }
                match news {
                    News::Happened(event) => {
                        if let Some(failure) = reader.borrow_mut().read(*event) {
                            tell(Told::Failed(failure));
                        }
                    }
                    News::Over { said, .. } => tell(Told::Over(said)),
                }
                true
            });
        };
        let Some(handle) = self.handle.clone() else {
            let told = RefCell::new(Vec::new());
            read(&|news| told.borrow_mut().push(news));
            told.into_inner().into_iter().for_each(|news| self.team_tells(news));
            return;
        };
        let number = *self.team.stories;
        thread::spawn(move || {
            read(&|told| {
                handle.update(move |state: &mut State, _| {
                    if *state.team.stories == number {
                        state.team_tells(told);
                    }
                });
            });
        });
    }

    fn team_tells(&mut self, told: Told) {
        let Some(story) = &mut self.team.story else { return };
        match told {
            Told::Run(run) => story.other = Some(*run),
            Told::Failed(failure) => {
                let before = story.failure().map(|failure| failure.test.clone());
                // One that waited where it stopped may have been carried on with, and failed again.
                story.failures.retain(|known| known.test != failure.test);
                story.failures.push(failure);
                if story.failure().map(|failure| &failure.test) != before.as_ref() {
                    self.show_failure();
                }
            }
            Told::Shown { of, bytes } => {
                if story.failure().is_some_and(|failure| failure.test == of) {
                    story.look = Look::picture(bytes);
                }
            }
            Told::Over(said) => {
                story.is_loading = false;
                story.problem = Some(said).filter(|said| !said.is_empty());
            }
        }
    }

    pub fn tell_failure(&mut self, title: Option<String>) {
        let Some(story) = &mut self.team.story else { return };
        let before = story.failure().map(|failure| failure.test.clone());
        story.title = title;
        if story.failure().map(|failure| &failure.test) != before.as_ref() {
            self.show_failure();
        }
    }

    /// Gets the picture of the failure that is told.
    fn show_failure(&mut self) {
        self.copied = None;
        let server = self.team.here().map(|place| place.server.clone());
        let Some(story) = &mut self.team.story else { return };
        story.look = None;
        let Some(failure) = story.failure() else { return };
        let (Some(server), Some(name)) = (server, failure.picture.clone()) else { return };
        let (run, of, number) = (story.run.clone(), failure.test.clone(), *self.team.stories);
        let get = move || Told::Shown { bytes: server.picture(&run, &name).unwrap_or_default(), of };
        let Some(handle) = self.handle.clone() else {
            self.team_tells(get());
            return;
        };
        thread::spawn(move || {
            let told = get();
            handle.update(move |state: &mut State, _| {
                if *state.team.stories == number {
                    state.team_tells(told);
                }
            });
        });
    }

    /// Opens the run that is told about, at its failure.
    pub fn open_team_run(&mut self) {
        if self.team.page == Page::Tests {
            return self.open_last_of_test();
        }
        if self.team.page == Page::Plugin {
            return;
        }
        let (Some(place), Some(story)) = (self.team.here(), &self.team.story) else { return };
        let Some(past) = self.team.told().map(Run::past) else { return };
        let test = story.failure().map(|failure| failure.test.clone());
        let server = Arc::new(place.server.clone());
        self.show_mine();
        self.open_from(server, past, true);
        self.selected = test;
    }

    /// What an agent needs to look into it.
    pub fn copy_team_failure(&mut self, tx: &mut Tx) {
        let Some(story) = &self.team.story else { return };
        let Some(failure) = story.failure() else { return };
        let mut said = format!("The test \"{}\" fails", failure.title);
        if let Some(run) = self.team.told() {
            said += &format!(" in run {} of {}", run.number, run.project);
            if let Some(branch) = &run.branch {
                said += &format!(" on the branch {branch}");
            }
        }
        said += &format!(".\n\n{}\n", failure.said);
        let others: Vec<_> = story.failures.iter().filter(|other| other.test != failure.test).collect();
        if !others.is_empty() {
            said += "\nThese fail too:\n";
            for other in others {
                said += &format!("- {}: {}\n", other.title, other.said.lines().next().unwrap_or_default());
            }
        }
        tx.copy(said);
        self.copied = Some("team");
    }
}
