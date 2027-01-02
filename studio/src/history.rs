//! How each test of the team's project went in the last runs, and since when it fails.

use std::{rc::Rc, sync::Arc, thread};

use jiff::ZonedDateTime;
use rune::{Color, El, GrowthSpec, ScrollSpec, col, el, row, text};

use crate::{
    aside::{self, Aside},
    board::{clock, line, marked},
    past,
    server::{OverTime, Problem, Run, Tests, Verdict},
    state::State,
    team::Page,
    ui::{BODY, Icon, Paint, SMALL, button, icon, label, press},
    words,
};

const ROW: f32 = 31.0;
const TIME: f32 = 48.0;

/// What is asked for: the place, the project, the branch and the newest run, as nothing changes before the next one.
type Question = (usize, String, Option<String>, Option<String>);

#[derive(Default)]
pub struct History {
    pub tests: Option<Tests>,
    pub problem: Option<Problem>,
    /// The id of the test that is told about; the first one that fails if it is not there.
    pub chosen: Option<String>,
    pub only: Option<Only>,
    pub aside: Aside,
    asked: Option<Question>,
}

/// Which tests are shown.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Only {
    Fail,
    SecondTry,
    Slower,
    Aside,
}

impl Only {
    pub const ALL: [(Self, &str, Icon); 4] = [
        (Self::Fail, "Fail now", Icon::Cross),
        (Self::SecondTry, "Pass on a second try", Icon::Round),
        (Self::Slower, "Get slower", Icon::Clock),
        (Self::Aside, "Set aside", Icon::Pause),
    ];

    fn lets_in(self, test: &OverTime) -> bool {
        match self {
            Self::Fail => matches!(test.trend(), Trend::Fails(..)),
            Self::SecondTry => matches!(test.trend(), Trend::SecondTry(..)),
            Self::Slower => test.slower().is_some(),
            Self::Aside => test.trend() == Trend::Aside,
        }
    }
}

/// In the words of people, how a test does.
#[derive(Debug, PartialEq)]
pub enum Trend {
    /// Since the run at this place, and whether it passed before.
    Fails(usize, bool),
    Aside,
    /// In so many of so many runs.
    SecondTry(usize, usize),
    Failed(usize, usize),
    Passes(usize),
    /// It did not run to its end in any.
    Unknown,
}

impl OverTime {
    pub fn title(&self) -> &str {
        self.titles.last().map_or(&*self.file, |title| title)
    }

    fn is_called(&self, wanted: &str) -> bool {
        self.titles.iter().chain([&self.file]).any(|name| name.to_lowercase().contains(wanted))
    }

    /// How it went each time it did, the last time first, with the place of the run.
    fn told(&self) -> impl Iterator<Item = (usize, Verdict)> {
        let all = self.runs.iter().enumerate().filter_map(|(at, went)| Some((at, went.as_ref()?.verdict)));
        all.filter(|(_, verdict)| !matches!(verdict, Verdict::NotRun | Verdict::Skipped | Verdict::Other))
    }

    pub fn trend(&self) -> Trend {
        let all: Vec<_> = self.told().collect();
        let failing: Vec<_> = all.iter().take_while(|(_, verdict)| *verdict == Verdict::Failed).collect();
        let count = |wanted| all.iter().filter(|(_, verdict)| *verdict == wanted).count();
        match (all.first(), failing.last()) {
            (None, _) => Trend::Unknown,
            (_, Some((at, _))) => Trend::Fails(*at, failing.len() < all.len()),
            (Some((_, Verdict::Aside)), _) => Trend::Aside,
            _ if count(Verdict::Flaky) > 0 => Trend::SecondTry(count(Verdict::Flaky), all.len()),
            _ if count(Verdict::Failed) > 0 => Trend::Failed(count(Verdict::Failed), all.len()),
            _ => Trend::Passes(all.len()),
        }
    }

    /// What it took before and what it takes now, in the middle of several runs each, if that is much more.
    pub fn slower(&self) -> Option<(f64, f64)> {
        const LATE: usize = 5;
        let passed = self.runs.iter().flatten().filter(|went| went.verdict == Verdict::Passed);
        let times: Vec<f64> = passed.filter_map(|went| went.duration).collect();
        if times.len() < 2 * LATE {
            return None;
        }
        let middle = |times: &[f64]| {
            let mut times = times.to_vec();
            times.sort_by(f64::total_cmp);
            times[times.len() / 2]
        };
        let (now, before) = (middle(&times[..LATE]), middle(&times[LATE..]));
        // A few milliseconds more say nothing.
        (now >= before * 1.5 && now - before >= 200.0).then_some((before, now))
    }

    /// Of its last run to the end.
    fn time(&self) -> Option<f64> {
        let (at, _) = self.told().next()?;
        self.runs[at].as_ref()?.duration
    }

    /// Why it failed, each with how often, the most frequent first.
    fn reasons(&self) -> Vec<(String, usize)> {
        let mut reasons: Vec<(String, usize)> = Vec::new();
        for error in self.runs.iter().flatten().filter_map(|went| went.error.as_deref()) {
            let said = words::failure("", error, None);
            match reasons.iter_mut().find(|(known, _)| *known == said) {
                Some((_, count)) => *count += 1,
                None => reasons.push((said, 1)),
            }
        }
        reasons.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
        reasons
    }
}

impl History {
    /// The tests to show, and the one that is told about.
    fn found(&self, wanted: &str) -> (Vec<&OverTime>, Option<&OverTime>) {
        let wanted = wanted.trim().to_lowercase();
        let tests = self.tests.iter().flat_map(|tests| &tests.tests).filter(|test| test.is_called(&wanted));
        let tests = tests.filter(|test| self.only.is_none_or(|only| only.lets_in(test)));
        let mut tests: Vec<_> = tests.collect();
        // Those of a file stay together, whichever run named them first.
        let mut files: Vec<&str> = Vec::new();
        tests.iter().for_each(|test| {
            if !files.contains(&&*test.file) {
                files.push(&test.file);
            }
        });
        tests.sort_by_key(|test| files.iter().position(|file| *file == test.file));
        let chosen = tests.iter().find(|test| Some(&test.test) == self.chosen.as_ref());
        let fails = || tests.iter().find(|test| matches!(test.trend(), Trend::Fails(..)));
        let chosen = chosen.or_else(fails).or(tests.first()).copied();
        (tests, chosen)
    }
}

impl History {
    pub fn count(&self, only: Option<Only>) -> usize {
        let tests = self.tests.iter().flat_map(|tests| &tests.tests);
        tests.filter(|test| only.is_none_or(|only| only.lets_in(test))).count()
    }
}

impl State {
    /// The project whose tests are shown: a page has one.
    fn project_shown(&self) -> Option<String> {
        let team = &self.team;
        let first = || team.fixes.projects.first().map(|project| project.id.clone());
        team.only.project.clone().or_else(first).or_else(|| team.runs.first().map(|run| run.project.clone()))
    }

    pub fn show_tests(&mut self) {
        self.team.page = Page::Tests;
        if self.team.only.state.is_some() || self.team.only.by.is_some() {
            self.limit_team(|only| (only.state, only.by) = (None, None));
        }
        self.ask_history();
    }

    pub fn ask_history(&mut self) {
        if self.team.page == Page::Tests {
            self.read_aside();
        }
        let (Some(project), Some(place)) = (self.project_shown(), self.team.here().cloned()) else { return };
        let branch = self.team.only.branch.clone();
        let over = self.team.runs.iter().find(|run| run.project == project && !run.state.goes_on());
        let question = (self.team.place, project.clone(), branch.clone(), over.map(|run| run.id.clone()));
        let history = &mut self.team.history;
        if self.team.page != Page::Tests || history.asked.as_ref() == Some(&question) {
            return;
        }
        let is_same = |known: &Question| (known.0, &known.1, &known.2) == (question.0, &project, &branch);
        if !history.asked.as_ref().is_some_and(is_same) {
            (history.tests, history.problem) = (None, None);
        }
        history.asked = Some(question.clone());
        let ask = move || place.server.tests(&place.account.id, &project, branch.as_deref());
        let Some(handle) = self.handle.clone() else {
            self.history_answers(ask());
            return;
        };
        thread::spawn(move || {
            let answer = ask();
            handle.update(move |state: &mut State, _| {
                if state.team.history.asked.as_ref() == Some(&question) {
                    state.history_answers(answer);
                }
            });
        });
    }

    fn history_answers(&mut self, answer: Result<Tests, Problem>) {
        let history = &mut self.team.history;
        match answer {
            Ok(tests) => (history.tests, history.problem) = (Some(tests), None),
            // It is asked again with the runs.
            Err(problem) => (history.problem, history.asked) = (Some(problem), None),
        }
    }

    pub fn step_through_tests(&mut self, is_down: bool) {
        let history = &self.team.history;
        let (tests, chosen) = history.found(&self.team.find.text);
        let at = tests.iter().position(|test| chosen.is_some_and(|chosen| chosen.test == test.test)).unwrap_or_default();
        let next = if is_down { at + 1 } else { at.saturating_sub(1) };
        if let Some(next) = tests.get(next).map(|test| test.test.clone()) {
            self.choose_test(next);
        }
    }

    fn choose_test(&mut self, id: String) {
        if self.team.history.chosen.as_ref() != Some(&id) {
            self.forget_aside();
        }
        self.team.history.chosen = Some(id);
    }

    /// Opens the last run in which the test that is told about failed, or its last one.
    pub fn open_last_of_test(&mut self) {
        let history = &self.team.history;
        let (_, Some(test)) = history.found(&self.team.find.text) else { return };
        let went = |wanted: &[Verdict]| test.told().find(|(_, verdict)| wanted.contains(verdict));
        let Some((at, _)) = went(&[Verdict::Failed, Verdict::Flaky]).or_else(|| test.told().next()) else { return };
        self.open_test_in(at);
    }

    fn open_test_in(&mut self, at: usize) {
        let history = &self.team.history;
        let (_, Some(test)) = history.found(&self.team.find.text) else { return };
        let Some(past) = history.tests.as_ref().and_then(|tests| tests.runs.get(at)).map(Run::past) else { return };
        let test = test.test.clone();
        let Some(server) = self.team.here().map(|place| Arc::new(place.server.clone())) else { return };
        self.team.history.chosen = Some(test.clone());
        self.show_mine();
        self.open_from(server, past, true);
        self.selected = Some(test);
    }
}

/// Why there is no list: a title, and what to do about it.
pub fn empty(state: &State) -> Option<(String, String)> {
    let history = &state.team.history;
    let said = |title: &str, more: &str| Some((title.to_owned(), more.to_owned()));
    match (&history.tests, &history.problem) {
        (None, Some(Problem::Said(why))) => said("The tests cannot be shown", why),
        (None, _) if state.project_shown().is_some() => said("Looking for tests…", ""),
        (Some(tests), _) if !tests.tests.is_empty() => {
            if history.found(&state.team.find.text).0.is_empty() {
                return said("There is none like that", "");
            }
            None
        }
        _ => said("There are no tests yet", "They come here as soon as a run is over."),
    }
}

/// What the page is about, beside its title.
pub fn about(state: &State) -> String {
    let count = state.team.history.tests.as_ref().map_or(0, |tests| tests.runs.len());
    let project = state.project_shown().unwrap_or_default();
    match count {
        0 => project,
        1 => format!("{project}, the last run"),
        _ => format!("{project}, the last {count} runs"),
    }
}

enum Line {
    File(String),
    Test(usize),
}

pub fn list(state: &State, paint: Paint, wide: f32, high: f32) -> El {
    let history = &state.team.history;
    let (tests, _) = history.found(&state.team.find.text);
    let mut lines = Vec::new();
    for (at, test) in tests.iter().enumerate() {
        if at == 0 || tests[at - 1].file != test.file {
            lines.push(Line::File(test.file.clone()));
        }
        lines.push(Line::Test(at));
    }
    let lines = Rc::new(lines);
    let known = Rc::clone(&lines);
    let rows = col().key("history-rows").w_full().growth(GrowthSpec::default()).virtual_rows(
        lines.len(),
        ROW,
        |_: &State, at| format!("history-{at}").into(),
        move |state: &State, at| {
            let history = &state.team.history;
            let (tests, chosen) = history.found(&state.team.find.text);
            match known.get(at) {
                Some(Line::File(file)) => {
                    row().h(ROW).w_full().px(16.0).pt(6.0).center_y().child(label(&**file, BODY, paint.soft))
                }
                Some(Line::Test(at)) => tests.get(*at).map_or_else(el, |test| {
                    let runs = history.tests.as_ref().map_or(&[][..], |tests| &tests.runs);
                    test_row(paint, test, runs, chosen.is_some_and(|chosen| chosen.test == test.test), wide)
                }),
                None => el(),
            }
        },
    );
    let list = col().key("team-list").role("listbox").label("Tests").w_full().grow(1.0).min_h(0.0);
    let runs = history.tests.as_ref().map_or(&[][..], |tests| &tests.runs);
    let list = list.scroll(ScrollSpec::default()).child(rows);
    col().size(wide, high).shrink().child(ends(paint, runs, wide)).child(list).child(legend(paint))
}

/// How wide the strips are, and what is said next to them.
fn widths(runs: &[Run], wide: f32) -> (f32, f32) {
    let rest = (wide - 32.0 - TIME - 36.0).max(0.0);
    ((rest * 0.42).min(runs.len() as f32 * 10.0), (rest * 0.24).min(150.0))
}

/// Which runs the strips begin and end with.
fn ends(paint: Paint, runs: &[Run], wide: f32) -> El {
    let (strip, note) = widths(runs, wide);
    let run =
        |run: Option<&Run>| label(run.map_or_else(String::new, |run| format!("Run {}", run.number)), SMALL, paint.faint).shrink();
    let ends = row().w(strip).shrink().justify_between();
    // Both need their place.
    let ends = if strip < 110.0 { ends.justify_end() } else { ends.child(run(runs.last())) };
    row()
        .h(ROW)
        .w_full()
        .shrink()
        .px(16.0)
        .gap(12.0)
        .center_y()
        .child(el().grow(1.0))
        .child(ends.child(run(runs.first())))
        .child(el().w(note).shrink())
        .child(row().w(TIME).shrink().justify_end().child(label("time", SMALL, paint.faint)))
}

/// How it went, the newest at the right.
fn strip(paint: Paint, test: &OverTime, runs: &[Run], wide: f32) -> El {
    let each = (wide / runs.len().max(1) as f32).min(10.0);
    let mut strip = row().w(wide).shrink().justify_end();
    for (went, run) in test.runs.iter().zip(runs).rev() {
        let mut cell = el().size(each, 16.0).shrink();
        if let Some(went) = went {
            let said = format!("Run {}, {}", run.number, went.verdict.said());
            cell = cell.help(said).child(mark(paint, went.verdict, (each - 2.0).max(1.0)).absolute(0.0, 0.0));
        }
        strip = strip.child(cell);
    }
    strip
}

pub fn mark(paint: Paint, verdict: Verdict, wide: f32) -> El {
    let mark = el().size(wide, 16.0).radius(2.5f32.min(wide / 2.0));
    match verdict {
        Verdict::Passed => mark.fill(paint.bar),
        Verdict::Failed => mark.fill(paint.red),
        Verdict::Flaky => mark.fill(paint.yellow).child(el().size(wide, 8.0).absolute(0.0, 0.0).fill(paint.red)),
        Verdict::Aside => mark.border(1.0, paint.soft),
        Verdict::Skipped | Verdict::NotRun | Verdict::Other => {
            el().size(wide, 16.0).child(el().size(wide, 2.0).absolute(0.0, 7.0).radius(1.0).fill(paint.bar))
        }
    }
}

fn legend(paint: Paint) -> El {
    let all = [Verdict::Passed, Verdict::Flaky, Verdict::Failed, Verdict::Aside, Verdict::Skipped];
    let mut legend = row().h(40.0).w_full().shrink().px(16.0).gap(16.0).center_y();
    for verdict in all {
        legend = legend.child(row().gap(6.0).center_y().shrink().child(mark(paint, verdict, 8.0)).child(label(
            verdict.said(),
            SMALL,
            paint.soft,
        )));
    }
    legend
}

fn note(test: &OverTime, runs: &[Run], paint: Paint) -> (String, Color) {
    match test.trend() {
        Trend::Fails(at, true) => (format!("fails since run {}", runs.get(at).map_or(0, |run| run.number)), paint.red),
        Trend::Fails(..) => ("fails".into(), paint.red),
        Trend::Aside => ("set aside".into(), paint.soft),
        Trend::SecondTry(some, all) => (format!("second try, {some} of {all}"), paint.soft),
        Trend::Failed(some, all) => (format!("failed, {some} of {all}"), paint.soft),
        Trend::Passes(_) if let Some((before, _)) = test.slower() => (format!("slower, was {}", words::time(before)), paint.soft),
        Trend::Passes(_) | Trend::Unknown => (String::new(), paint.soft),
    }
}

fn test_row(paint: Paint, test: &OverTime, runs: &[Run], is_chosen: bool, wide: f32) -> El {
    let (note, colour) = note(test, runs, paint);
    let time = test.time().map(words::time).unwrap_or_default();
    let said = format!("{}, {}", test.title(), if note.is_empty() { "passes" } else { &note });
    let (strip_wide, note_wide) = widths(runs, wide);
    let inside = row()
        .child(label(test.title(), BODY, paint.ink).pl(12.0).grow(1.0).min_w(0.0))
        .child(strip(paint, test, runs, strip_wide))
        .child(label(note, SMALL, colour).w(note_wide).shrink())
        .child(row().w(TIME).shrink().justify_end().child(label(time, SMALL, paint.faint)));
    let id = test.test.clone();
    line(paint, format!("test-{}", test.test), said, is_chosen, ROW, inside)
        .on_press(move |state: &mut State| state.choose_test(id.clone()))
}

fn sentence(test: &OverTime, runs: &[Run]) -> String {
    let title = test.title();
    let times = |count: usize| if count == 1 { "the last run".to_owned() } else { format!("all of the last {count} runs") };
    match test.trend() {
        Trend::Fails(at, true) => format!("“{title}” fails since run {}.", runs.get(at).map_or(0, |run| run.number)),
        Trend::Fails(..) => format!("“{title}” failed in {}.", times(test.told().count())),
        Trend::Aside => format!("“{title}” fails, and is set aside."),
        Trend::SecondTry(some, all) => format!("“{title}” passed only on a second try in {some} of {all} runs."),
        Trend::Failed(some, all) => format!("“{title}” failed in {some} of {all} runs, and passes now."),
        Trend::Passes(all) => format!("“{title}” passed in {}.", times(all)),
        Trend::Unknown => format!("“{title}” did not run to its end."),
    }
}

/// What is known about one test: a sentence, why it failed, and each of its runs.
pub fn story(state: &State, paint: Paint, wide: f32, high: f32) -> El {
    let history = &state.team.history;
    let whole = col().key("test-story").size(wide, high).shrink();
    let (Some(tests), (_, Some(test))) = (&history.tests, history.found(&state.team.find.text)) else { return whole };
    let place = format!("{}:{}", test.file, test.line);
    let mut top = col().w_full().shrink().padding(18.0).gap(10.0).child(label(place, BODY, paint.soft));
    top = top.child(marked(paint, sentence(test, &tests.runs)));
    let reasons = test.reasons();
    let all: usize = reasons.iter().map(|(_, count)| count).sum();
    for (said, count) in reasons.into_iter().take(4) {
        let whole = text(said.clone()).font(BODY.lh(18.0)).color(paint.ink).max_lines(3).wrap_anywhere();
        let said = whole.help_when_truncated(said).grow(1.0).min_w(0.0);
        let often = label(format!("{count} of {all}"), SMALL, paint.faint).shrink();
        top = top.child(row().w_full().gap(12.0).child(said).child(often));
    }
    if let Some((before, now)) = test.slower() {
        let said = format!("It takes {} in its last runs, and took {} before.", words::time(now), words::time(before));
        top = top.child(text(said).font(BODY.lh(18.0)).color(paint.ink).wrap_anywhere());
    }
    if test.told().next().is_some() {
        top = top.child(row().pt(4.0).child(button(paint, "open-last", "Open the last one", None, "↵", true, |state, _| {
            state.open_last_of_test();
        })));
    }
    let began = match test.trend() {
        Trend::Fails(at, true) => Some(at),
        _ => None,
    };
    let mut runs = col().w_full().shrink().px(10.0).py(10.0);
    for (at, (went, run)) in test.runs.iter().zip(&tests.runs).enumerate() {
        let Some(went) = went else { continue };
        let started = past::time(run.started);
        let is_today = started.date() == ZonedDateTime::now().date();
        let when = if is_today { clock(run.started) } else { started.strftime("%-d %b").to_string() };
        let how = if began == Some(at) { "began to fail" } else { went.verdict.said() };
        let (shows, colour) = match went.verdict {
            Verdict::Failed => (Icon::Cross, paint.red),
            Verdict::Flaky => (Icon::Round, paint.yellow),
            Verdict::Passed => (Icon::Tick, paint.faint),
            _ => (Icon::Mark, paint.faint),
        };
        let time = went.duration.map(words::time).unwrap_or_default();
        let inside = row()
            .h(28.0)
            .w_full()
            .px(8.0)
            .gap(8.0)
            .center_y()
            .a11y_hidden()
            .child(icon(shows, colour))
            .child(label(format!("Run {}", run.number), BODY, paint.ink).w(64.0).shrink())
            .child(label(how, BODY, if began == Some(at) { paint.red } else { paint.soft }).grow(1.0).min_w(0.0))
            .child(label(when, SMALL, paint.faint).shrink())
            .child(row().w(TIME).shrink().justify_end().child(label(time, SMALL, paint.faint)));
        let said = format!("Run {}, {how}", run.number);
        runs = runs.child(
            press(format!("of-test-{}", run.id), said, move |state, _| state.open_test_in(at))
                .w_full()
                .h(28.0)
                .shrink()
                .radius(6.0)
                .hover_fill(paint.up)
                .child(inside),
        );
    }
    let inside = col().key("test-story-inside").w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec::default());
    let line = || el().w_full().h(1.0).fill(paint.line);
    let inside = inside.child(top);
    let inside = match aside::view(state, paint, test) {
        Some(aside) => inside.child(line()).child(aside),
        None => inside,
    };
    whole.child(inside.child(line()).child(runs))
}
