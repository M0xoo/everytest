//! The pages that plugins add, and what they say next to a result. `everytest pages` holds the plugins, and passes on what is
//! asked here.

use std::{
    collections::HashMap,
    fs,
    path::PathBuf,
    sync::mpsc::{Receiver, Sender, channel},
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use base64::{Engine as _, prelude::BASE64_STANDARD};
use everytest_protocol::{
    ErrorCode,
    studio::{
        self, ABOUT, ACT, AGREE, About, Act, Action, Ask, Begun, Block, Done, Entry, LARGEST_PICTURE, Own, PAGE, REFUSE, Reply,
        START, Subject, Target, There, Wish,
    },
};
use serde::Serialize;
use serde_json::{json, value::to_raw_value};

use crate::{
    model::{Look, Status},
    runner,
    state::{State, notes},
    team::Page,
};

/// How a plugin does.
pub enum Stand {
    Starts,
    /// Somebody has to agree to this first.
    Asks(String),
    There(Vec<Entry>),
    Failed(String),
}

pub struct Plugin {
    pub name: String,
    pub stand: Stand,
    /// It never has anything to say about a result.
    is_silent: bool,
}

/// Where a button is.
#[derive(Clone, PartialEq)]
pub enum Spot {
    Page(Ask),
    About(Subject),
}

/// A block, with its picture if it is one.
pub struct Shown {
    pub block: Block,
    pub look: Option<Look>,
}

/// A page that is open.
pub struct Open {
    pub plugin: usize,
    /// Missing as long as the plugin has not said which pages it has.
    pub ask: Option<Ask>,
    pub blocks: Option<Vec<Shown>>,
    pub problem: Option<String>,
    /// The pages that led here.
    pub before: Vec<Ask>,
}

/// What a plugin says about a result.
pub struct Said {
    pub plugin: usize,
    pub blocks: Vec<Shown>,
    pub problem: Option<String>,
}

enum Question {
    Begin(usize),
    Page(usize, Ask),
    About(usize, Subject),
    Act(usize, Spot, String),
}

type Heard = (usize, Option<String>);

/// A button, by its plugin, its place and its id.
pub type Button = (usize, Spot, String);

pub struct Pages {
    wishes: Option<Sender<String>>,
    /// Which project it is, to leave out what the plugins of another one still say.
    number: usize,
    heard: (Sender<Heard>, Receiver<Heard>),
    asked: HashMap<u64, Question>,
    last: u64,
    /// The last question for a page.
    last_page: u64,
    is_known: bool,
    pub plugins: Vec<Plugin>,
    pub open: Option<Open>,
    pub about: Option<Subject>,
    pub said: Vec<Said>,
    /// The button whose question is to be answered.
    pub sure: Option<Button>,
    /// The button whose work goes on.
    pub doing: Option<Button>,
    /// What came of the last one, or why nothing did.
    pub done: Option<(Button, Result<String, String>)>,
    /// Pages that may take the place of ours: the folder, the plugin and the page.
    pub taken: Vec<(PathBuf, String, String)>,
}

impl Default for Pages {
    fn default() -> Self {
        Self {
            wishes: None,
            number: 0,
            heard: channel(),
            asked: HashMap::new(),
            last: 0,
            last_page: 0,
            is_known: false,
            plugins: Vec::new(),
            open: None,
            about: None,
            said: Vec::new(),
            sure: None,
            doing: None,
            done: None,
            taken: Vec::new(),
        }
    }
}

impl Plugin {
    /// As people call it: without the folder and the ending of a file.
    pub fn short(&self) -> &str {
        let name = self.name.rsplit(['/', '\\']).next().unwrap_or(&self.name);
        [".mjs", ".cjs", ".js"].into_iter().find_map(|ending| name.strip_suffix(ending)).unwrap_or(name)
    }

    pub fn entries(&self) -> &[Entry] {
        if let Stand::There(entries) = &self.stand { entries } else { &[] }
    }
}

impl Shown {
    fn all(blocks: Vec<Block>) -> Vec<Self> {
        let shown = |block| {
            let look = match &block {
                Block::Picture { data, .. } if data.len() / 4 * 3 <= LARGEST_PICTURE => {
                    BASE64_STANDARD.decode(data).ok().and_then(Look::picture)
                }
                _ => None,
            };
            Self { block, look }
        };
        blocks.into_iter().map(shown).collect()
    }
}

/// Where it is noted which pages take the place of ours.
fn noted() -> Option<PathBuf> {
    Some(notes()?.with_file_name("pages.json"))
}

impl State {
    /// Starts the plugins of the project that is open.
    pub fn start_pages(&mut self) {
        let number = self.pages.number + 1;
        self.pages = Pages { number, ..Pages::default() };
        if self.team.page == Page::Plugin {
            self.team.page = Page::Runs;
        }
        let Some(root) = self.root.clone() else { return };
        if self.handle.is_some() {
            let known = noted().and_then(|file| fs::read(file).ok());
            self.pages.taken = known.and_then(|known| serde_json::from_slice(&known).ok()).unwrap_or_default();
        }
        let (heard, handle) = (self.pages.heard.0.clone(), self.handle.clone());
        self.pages.wishes = Some(runner::talk(&root, "pages", move |line| {
            let _ = heard.send((number, line));
            if let Some(handle) = &handle {
                handle.update(|state: &mut State, tx| {
                    for link in state.hear_pages() {
                        let _ = tx.open_url_redacted(&link);
                    }
                });
            }
        }));
    }

    /// Takes in what the plugins answered. Gives the links to open.
    pub fn hear_pages(&mut self) -> Vec<String> {
        let mut links = Vec::new();
        while let Ok((number, line)) = self.pages.heard.1.try_recv() {
            if number == self.pages.number {
                links.extend(self.take_line(line));
            }
        }
        links
    }

    /// Waits until each question has its answer.
    pub fn wait_for_pages(&mut self) -> Vec<String> {
        let mut links = Vec::new();
        while self.pages.wishes.is_some() && (!self.pages.is_known || !self.pages.asked.is_empty()) {
            let Ok((number, line)) = self.pages.heard.1.recv() else { break };
            if number == self.pages.number {
                links.extend(self.take_line(line));
            }
        }
        links
    }

    fn take_line(&mut self, line: Option<String>) -> Option<String> {
        let Some(line) = line else {
            self.pages.wishes = None;
            self.pages.doing = None;
            self.pages.asked.clear();
            for plugin in &mut self.pages.plugins {
                plugin.stand = Stand::Failed("It ended.".into());
            }
            return None;
        };
        if !self.pages.is_known {
            let There { plugins, .. } = serde_json::from_str(&line).ok()?;
            self.pages.is_known = true;
            let plugin = |name| Plugin { name, stand: Stand::Starts, is_silent: false };
            self.pages.plugins = plugins.into_iter().map(plugin).collect();
            (0..self.pages.plugins.len()).for_each(|plugin| self.begin(plugin, START));
            return None;
        }
        let Reply { id, result, error } = serde_json::from_str(&line).ok()?;
        let question = self.pages.asked.remove(&id)?;
        let result = result.as_ref().map_or("null", |result| result.get());
        let problem = error.map(|error| (error.code, error.message));
        match question {
            Question::Begin(plugin) => self.begun(plugin, read(result, problem)),
            Question::Page(plugin, ask) => self.page_came(plugin, &ask, read(result, problem)),
            Question::About(plugin, subject) => self.about_came(plugin, &subject, read(result, problem)),
            Question::Act(plugin, spot, id) => return self.acted((plugin, spot, id), read(result, problem)),
        }
        None
    }

    fn ask_plugin(&mut self, plugin: usize, action: &str, params: &impl Serialize, question: Question) {
        let Some(wishes) = &self.pages.wishes else { return };
        self.pages.last += 1;
        let wish = Wish { id: self.pages.last, plugin, action: action.to_owned(), params: to_raw_value(params).ok() };
        if serde_json::to_string(&wish).is_ok_and(|wish| wishes.send(wish).is_ok()) {
            self.pages.asked.insert(self.pages.last, question);
        }
    }

    // --- the plugins ---

    fn begin(&mut self, plugin: usize, how: &str) {
        self.pages.plugins[plugin].stand = Stand::Starts;
        self.ask_plugin(plugin, how, &json!({}), Question::Begin(plugin));
    }

    pub fn agree_to(&mut self, plugin: usize) {
        self.begin(plugin, AGREE);
    }

    /// Ends one, which is asked about again before it runs.
    pub fn refuse(&mut self, plugin: usize) {
        self.pages.said.retain(|said| said.plugin != plugin);
        self.show_plugin(Open { plugin, ask: None, blocks: None, problem: None, before: Vec::new() });
        self.begin(plugin, REFUSE);
    }

    /// Starts one again that did not start, or that ended.
    pub fn start_again(&mut self, plugin: usize) {
        if self.pages.wishes.is_some() {
            self.begin(plugin, START);
        } else {
            self.start_pages();
        }
    }

    fn begun(&mut self, plugin: usize, answer: Result<Begun, Problem>) {
        self.pages.plugins[plugin].stand = match answer {
            Ok(Begun::Pages(pages)) => Stand::There(pages.pages),
            Ok(Begun::Asks(question)) => Stand::Asks(question),
            Err((_, why)) => Stand::Failed(why),
        };
        if let Some(subject) = self.pages.about.clone() {
            self.ask_about(plugin, subject);
        }
        if self.pages.open.as_ref().is_some_and(|open| open.plugin == plugin && open.ask.is_none()) {
            self.open_plugin(plugin);
        }
    }

    // --- pages ---

    /// Shows the first page of a plugin, or how it does if it has none.
    pub fn open_plugin(&mut self, plugin: usize) {
        let first = self.pages.plugins.get(plugin).and_then(|plugin| plugin.entries().first());
        match first.map(|entry| entry.id.clone()) {
            Some(page) => self.open_page(plugin, Ask { page, at: None }),
            None => self.show_plugin(Open { plugin, ask: None, blocks: None, problem: None, before: Vec::new() }),
        }
    }

    pub fn open_page(&mut self, plugin: usize, ask: Ask) {
        self.show_plugin(Open { plugin, ask: Some(ask), blocks: None, problem: None, before: Vec::new() });
    }

    fn show_plugin(&mut self, open: Open) {
        if !self.team.is_shown {
            self.show_team();
        }
        (self.team.page, self.team.menu) = (Page::Plugin, None);
        (self.pages.sure, self.pages.done) = (None, None);
        self.pages.open = Some(open);
        self.ask_page();
    }

    pub fn back_to_page(&mut self) {
        let Some(mut open) = self.pages.open.take() else { return };
        open.ask = open.before.pop();
        self.show_plugin(Open { blocks: None, problem: None, ..open });
    }

    pub fn ask_page(&mut self) {
        let Some(Open { plugin, ask: Some(ask), .. }) = &self.pages.open else { return };
        let (plugin, ask) = (*plugin, ask.clone());
        self.ask_plugin(plugin, PAGE, &ask.clone(), Question::Page(plugin, ask));
        self.pages.last_page = self.pages.last;
    }

    fn page_came(&mut self, plugin: usize, ask: &Ask, answer: Result<studio::Page, Problem>) {
        let Some(open) = &mut self.pages.open else { return };
        if (open.plugin, open.ask.as_ref()) != (plugin, Some(ask)) {
            return;
        }
        match answer {
            Ok(page) => {
                (open.blocks, open.problem) = (Some(Shown::all(page.blocks)), None);
                if let Some(seconds) = page.again {
                    self.ask_page_after(Duration::from_secs(seconds.max(3).into()));
                }
            }
            // What is known already stays.
            Err((_, why)) => open.problem = Some(why),
        }
    }

    fn ask_page_after(&self, pause: Duration) {
        let Some(handle) = self.handle.clone() else { return };
        let (number, last) = (self.pages.number, self.pages.last_page);
        thread::spawn(move || {
            thread::sleep(pause);
            handle.update(move |state: &mut State, _| {
                let is_shown = state.team.is_shown && state.team.page == Page::Plugin;
                if is_shown && (state.pages.number, state.pages.last_page) == (number, last) {
                    state.ask_page();
                }
            });
        });
    }

    /// The page of a plugin that is in the place of ours.
    pub fn stand_in(&self, own: Own) -> Option<(usize, &Entry)> {
        let of = |(at, plugin): (usize, &'_ Plugin)| -> Option<(usize, usize)> {
            let entry = plugin.entries().iter().position(|entry| entry.replaces == Some(own) && self.is_taken(plugin, entry))?;
            Some((at, entry))
        };
        let (plugin, entry) = self.pages.plugins.iter().enumerate().find_map(of)?;
        Some((plugin, &self.pages.plugins[plugin].entries()[entry]))
    }

    /// Which of our pages the one that is open stands in for.
    pub fn replaced_by_open(&self) -> Option<Own> {
        let open = self.pages.open.as_ref()?;
        let page = &open.ask.as_ref()?.page;
        let plugin = self.pages.plugins.get(open.plugin)?;
        let entry = plugin.entries().iter().find(|entry| entry.id == *page)?;
        entry.replaces.filter(|own| self.stand_in(*own).is_some_and(|(at, is)| at == open.plugin && is.id == entry.id))
    }

    /// Shows our own page, also where another stands in for it.
    pub fn show_ours(&mut self, own: Own) {
        if own == Own::Tests {
            return self.show_tests();
        }
        self.team.page = Page::Fixes;
        self.choose_first();
    }

    fn is_taken(&self, plugin: &Plugin, entry: &Entry) -> bool {
        let is_it = |(root, name, page): &(PathBuf, String, String)| {
            self.root.as_ref() == Some(root) && *name == plugin.name && *page == entry.id
        };
        self.pages.taken.iter().any(is_it)
    }

    /// Puts a page in the place of ours, or ours back.
    pub fn take_place(&mut self, plugin: usize, page: &str, is_taken: bool) {
        let (Some(root), Some(plugin)) = (self.root.clone(), self.pages.plugins.get(plugin)) else { return };
        let own = |page: &str| plugin.entries().iter().find(|entry| entry.id == page).and_then(|entry| entry.replaces);
        let Some(wanted) = own(page) else { return };
        // There is one for each of ours.
        let stand_in = self.stand_in(wanted).map(|(plugin, entry)| (self.pages.plugins[plugin].name.clone(), entry.id.clone()));
        let name = plugin.name.clone();
        self.pages.taken.retain(|(of, name, page)| *of != root || stand_in.as_ref() != Some(&(name.clone(), page.clone())));
        if is_taken {
            self.pages.taken.push((root, name, page.to_owned()));
        }
        if self.handle.is_some()
            && let Some(file) = noted()
        {
            let _ = fs::write(file, serde_json::to_vec(&self.pages.taken).unwrap_or_default());
        }
    }

    // --- what is said about a result ---

    /// The result that is shown now.
    fn subject(&self) -> Option<Subject> {
        self.pages.wishes.as_ref()?;
        if self.team.is_shown {
            return self.team.subject();
        }
        let test = self.selected()?;
        let status = match test.status {
            Status::Passed => "passed",
            Status::Failed | Status::Aside => "failed",
            _ => return None,
        };
        let team_run = self.opened.as_ref().filter(|opened| opened.is_of_team).map(|opened| opened.past.id.clone());
        Some(Subject {
            run: team_run,
            project: None,
            commit: None,
            test: Some(studio::Test {
                file: self.name_of(&test.listed.file),
                line: test.listed.line,
                titles: test.listed.titles.clone(),
                status: status.into(),
                error: test.errors.first().map(|error| error.message.clone()),
            }),
        })
    }

    /// Asks the plugins about the result that is shown, if it is another one than before. Gives whether it is.
    pub fn look_at_result(&mut self) -> bool {
        let subject = self.subject();
        if subject == self.pages.about {
            return false;
        }
        self.pages.about.clone_from(&subject);
        self.pages.said.clear();
        if let Some(subject) = subject {
            (0..self.pages.plugins.len()).for_each(|plugin| self.ask_about(plugin, subject.clone()));
        }
        true
    }

    fn ask_about(&mut self, plugin: usize, subject: Subject) {
        let is_open = |plugin: &Plugin| matches!(plugin.stand, Stand::There(_)) && !plugin.is_silent;
        if self.pages.plugins.get(plugin).is_some_and(is_open) {
            self.ask_plugin(plugin, ABOUT, &subject.clone(), Question::About(plugin, subject));
        }
    }

    fn about_came(&mut self, plugin: usize, subject: &Subject, answer: Result<About, Problem>) {
        if let Err((ErrorCode::Unsupported, _)) = answer {
            self.pages.plugins[plugin].is_silent = true;
            return;
        }
        if self.pages.about.as_ref() != Some(subject) {
            return;
        }
        let said = match answer {
            Ok(about) => Said { plugin, blocks: Shown::all(about.blocks), problem: None },
            Err((_, why)) => Said { plugin, blocks: Vec::new(), problem: Some(why) },
        };
        self.pages.said.retain(|known| known.plugin != plugin);
        self.pages.said.push(said);
        self.pages.said.sort_by_key(|said| said.plugin);
    }

    // --- what buttons and links do ---

    /// A button of a plugin was pressed.
    pub fn press_action(&mut self, plugin: usize, spot: &Spot, action: &Action) {
        let button = (plugin, spot.clone(), action.id.clone());
        if self.pages.doing.is_some() {
            return;
        }
        self.pages.done = None;
        if action.sure.is_some() && self.pages.sure.as_ref() != Some(&button) {
            self.pages.sure = Some(button);
            return;
        }
        self.pages.sure = None;
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
        let (page, about) = match spot.clone() {
            Spot::Page(ask) => (Some(ask), None),
            Spot::About(subject) => (None, Some(subject)),
        };
        let act = Act { action: action.id.clone(), press: format!("{now:x}-{}", self.pages.last), page, about };
        if self.pages.wishes.is_none() {
            self.pages.done = Some((button, Err("The plugin does not run any more.".into())));
            return;
        }
        self.pages.doing = Some(button);
        self.ask_plugin(plugin, ACT, &act, Question::Act(plugin, spot.clone(), action.id.clone()));
    }

    fn acted(&mut self, button: Button, answer: Result<Done, Problem>) -> Option<String> {
        self.pages.doing = None;
        let (plugin, spot, _) = button.clone();
        let (said, open) = match answer {
            Ok(done) => (Ok(done.said.unwrap_or_else(|| "Done".into())), done.open),
            Err((_, why)) => (Err(why), None),
        };
        // Both may say something else now.
        match &spot {
            Spot::Page(_) => self.ask_page(),
            Spot::About(subject) => self.ask_about(plugin, subject.clone()),
        }
        let link = open.and_then(|open| self.follow(plugin, &open));
        self.pages.done = Some((button, said));
        link
    }

    /// Goes where a press leads. Gives the link if that is outside.
    pub fn follow(&mut self, plugin: usize, target: &Target) -> Option<String> {
        match target {
            Target::Url { url } => return leads_out(url).then(|| url.clone()),
            Target::Run { run } => {
                if !self.team.is_shown {
                    self.show_team();
                }
                self.team.page = Page::Runs;
                self.choose_run(run, None);
            }
            Target::Page { page, at } => {
                let ask = Ask { page: page.clone(), at: at.clone() };
                let before = match self.pages.open.take() {
                    Some(mut open) if open.plugin == plugin && self.team.page == Page::Plugin => {
                        open.before.extend(open.ask);
                        open.before
                    }
                    _ => Vec::new(),
                };
                self.show_plugin(Open { plugin, ask: Some(ask), blocks: None, problem: None, before });
            }
            Target::Unknown => {}
        }
        None
    }
}

pub fn leads_out(url: &str) -> bool {
    ["http://", "https://"].iter().any(|begin| url.get(..begin.len()).is_some_and(|is| is.eq_ignore_ascii_case(begin)))
}

type Problem = (ErrorCode, String);

fn read<T: serde::de::DeserializeOwned>(result: &str, problem: Option<Problem>) -> Result<T, Problem> {
    match problem {
        Some(problem) => Err(problem),
        None => {
            serde_json::from_str(result).map_err(|error| (ErrorCode::Internal, format!("Its answer cannot be read: {error}")))
        }
    }
}
