//! Sets a test aside in the project that is open, in the file that the engine reads.

use std::{fs, io, path::Path};

use jiff::{Timestamp, ToSpan, civil::Date, tz::TimeZone};
use rune::{El, TextEdit, col, row, text, text_input};
use serde::{Deserialize, Serialize};

use crate::{
    server::OverTime,
    state::State,
    ui::{BODY, Icon, Paint, SMALL, STRONG, button, label},
};

pub const FILE: &str = "everytest.aside.json";

/// As `aside.rs` of the engine reads it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Line {
    test: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    project: Option<String>,
    why: String,
    /// The last day, such as 2027-01-12.
    until: String,
}

pub struct Aside {
    lines: Result<Vec<Line>, String>,
    why: TextEdit,
    until: TextEdit,
    problem: Option<String>,
}

impl Default for Aside {
    fn default() -> Self {
        let soon = today().saturating_add(14.days());
        Self { lines: Ok(Vec::new()), why: TextEdit::new(""), until: TextEdit::new(soon.to_string()), problem: None }
    }
}

/// The day is the same on every machine.
fn today() -> Date {
    TimeZone::UTC.to_datetime(Timestamp::now()).date()
}

fn read(root: &Path) -> Result<Vec<Line>, String> {
    match fs::read(root.join(FILE)) {
        Ok(text) => serde_json::from_slice(&text).map_err(|error| format!("{FILE} cannot be read: {error}")),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(format!("{FILE} cannot be read: {error}")),
    }
}

fn write(root: &Path, lines: &[Line]) -> Result<(), String> {
    let text = serde_json::to_string_pretty(lines).map_err(|error| error.to_string())? + "\n";
    fs::write(root.join(FILE), text).map_err(|error| format!("{FILE} cannot be written: {error}"))
}

fn name(test: &OverTime) -> String {
    [&test.file].into_iter().chain(&test.titles).map(|part| &**part).collect::<Vec<_>>().join(" › ")
}

impl Aside {
    /// What is said of a project counts, and not what is said of all.
    fn line(&self, test: &OverTime) -> Option<&Line> {
        let name = name(test);
        let of = |wanted: Option<&str>| {
            self.lines.iter().flatten().find(|line| line.test == name && line.project.as_deref() == wanted)
        };
        of(Some(&test.project)).or_else(|| of(None))
    }
}

#[cfg(all(test, unix))]
impl Aside {
    pub fn fill(&mut self, why: &str, until: &str) {
        (self.why, self.until) = (TextEdit::new(why), TextEdit::new(until));
    }
}

impl State {
    pub fn read_aside(&mut self) {
        self.team.history.aside.lines = self.project_folder().map_or(Ok(Vec::new()), read);
    }

    pub fn forget_aside(&mut self) {
        let aside = &mut self.team.history.aside;
        (aside.why, aside.problem) = (TextEdit::new(""), None);
    }

    fn set_aside(&mut self, test: &OverTime) {
        let aside = &self.team.history.aside;
        let why = aside.why.text.trim().to_owned();
        let until = aside.until.text.trim().parse::<Date>();
        let done = match (until, self.project_folder()) {
            _ if why.is_empty() => Err("Say why, for those who read it later.".into()),
            (Ok(until), Some(root)) if until >= today() => read(root).and_then(|mut lines| {
                let (name, project) = (name(test), Some(test.project.clone()).filter(|project| !project.is_empty()));
                lines.retain(|line| line.test != name || line.project != project);
                lines.push(Line { test: name, project, why, until: until.to_string() });
                write(root, &lines)
            }),
            (Ok(_), Some(_)) => Err("That day is over.".into()),
            (Err(_), _) => Err("Write the day such as 2027-01-12.".into()),
            (_, None) => return,
        };
        self.changed_aside(done);
    }

    fn take_back(&mut self, test: &OverTime) {
        let (Some(line), Some(root)) = (self.team.history.aside.line(test).cloned(), self.project_folder()) else { return };
        let done = read(root).and_then(|mut lines| {
            lines.retain(|known| (&known.test, &known.project) != (&line.test, &line.project));
            write(root, &lines)
        });
        self.changed_aside(done);
    }

    fn changed_aside(&mut self, done: Result<(), String>) {
        if done.is_ok() {
            self.forget_aside();
        }
        self.team.history.aside.problem = done.err();
        self.read_aside();
    }
}

/// What can be done about a test, if its project is open on this computer.
pub fn view(state: &State, paint: Paint, test: &OverTime) -> Option<El> {
    let root = state.project_folder()?;
    if !root.join(&test.file).is_file() {
        return None;
    }
    let aside = &state.team.history.aside;
    let said = |said: String| text(said).font(BODY.lh(18.0)).color(paint.soft).wrap_anywhere().selectable(true);
    let mut all = col().key("aside").w_full().shrink().padding(18.0).gap(10.0).child(label("Set aside", STRONG, paint.ink));
    let held = test.clone();
    if let Err(why) = &aside.lines {
        return Some(all.child(said(why.clone())));
    }
    if let Some(line) = aside.line(test) {
        let until = line.until.parse::<Date>().ok();
        let was = if until.is_some_and(|until| until < today()) {
            "It was set aside until"
        } else {
            "It still runs, and fails no run until"
        };
        let day = until.map_or_else(|| line.until.clone(), |until| until.strftime("%-d %b %Y").to_string());
        all = all.child(said(format!("{was} {day}: {}", line.why)));
        let back = button(paint, "take-back", "Take it back", None, "", false, move |state, _| state.take_back(&held));
        all = all.child(row().child(back));
    } else {
        let field = |name: &'static str, of: &TextEdit, hint: &str, change: fn(&mut State) -> &mut TextEdit| {
            let input = text_input(of, BODY.lh(20.0))
                .key(format!("aside-{name}"))
                .label(name)
                .single_line()
                .grow(1.0)
                .min_w(0.0)
                .color(paint.ink)
                .placeholder(hint, paint.faint)
                .on_edit(change);
            let input = row().h(28.0).px(8.0).grow(1.0).min_w(0.0).center_y().radius(6.0).border(1.0, paint.line).child(input);
            row().w_full().gap(12.0).center_y().child(label(name, BODY, paint.soft).w(40.0).shrink()).child(input)
        };
        let set =
            button(paint, "set-aside", "Set it aside", Some(Icon::Pause), "", false, move |state, _| state.set_aside(&held));
        all = all
            .child(said("It still runs and is reported, but no longer fails a run.".into()))
            .child(field("Why", &aside.why, "The greeting comes late", |state| &mut state.team.history.aside.why))
            .child(field("Until", &aside.until, "2027-01-12", |state| &mut state.team.history.aside.until).child(set));
    }
    if let Some(problem) = &aside.problem {
        all = all.child(text(problem.clone()).font(BODY.lh(18.0)).color(paint.red).wrap_anywhere());
    }
    Some(all.child(
        text(format!("Changes {FILE} in this project, to be reviewed like code.")).font(SMALL).color(paint.faint).wrap_anywhere(),
    ))
}
