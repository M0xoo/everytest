//! Records a test: what somebody does in the picture of the page becomes its lines, each of which has run already.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::mpsc::{Receiver, Sender, channel},
};

use everytest_protocol::{
    event::{Event, Listed, Seen},
    studio::Steps,
};
use rune::{Cursor, El, GesturePhase, Key, KeyEvent, ScrollSpec, TextEdit, Tx, col, el, row, text, text_input};

use crate::{
    code,
    model::{Status, Test},
    panel::coloured,
    runner, stage,
    state::State,
    ui::{BODY, Icon, MONO, Paint, SMALL, STRONG, button, icon, icon_button, label, press},
    view::TOP,
    words,
};

const CODE: f32 = 420.0;
const NAME: &str = "new test";

/// What is asked of the page.
enum Ask {
    /// More lines of the test.
    Do(Vec<String>),
    /// All lines again, in a new page.
    Again,
    /// Something that is no part of the test.
    Move,
}

pub struct Line {
    pub code: String,
    pub took: f64,
}

/// A small field or menu at an element.
pub enum Over {
    /// What goes into a field.
    Type(usize),
    Check(usize),
    /// Which words an element is to have.
    Says(usize),
}

pub struct Recording {
    wishes: Option<Sender<String>>,
    heard: (Sender<Option<String>>, Receiver<Option<String>>),
    asked: Option<Ask>,
    /// Whether the next step begins in a new page.
    is_fresh: bool,
    /// How far to scroll once the page is free.
    scrolls: f32,
    /// The steps that go on, with their lines.
    steps: Vec<(u64, u32)>,
    /// Why one of them failed. The page stays open, so the engine does not call it the end of a test.
    failed: Option<String>,
    pub lines: Vec<Line>,
    /// What the last steps took, by their line.
    took: Vec<f64>,
    /// The page as it is, and as it will be after what goes on now.
    pub page: Test,
    next: Test,
    pub address: TextEdit,
    pub name: TextEdit,
    pub typed: TextEdit,
    pub pointed: Option<usize>,
    pub over: Option<Over>,
    pub is_checking: bool,
    pub hides_code: bool,
    pub problem: Option<String>,
}

fn empty() -> Test {
    Test::new(Listed {
        id: String::new(),
        project: String::new(),
        file: PathBuf::new(),
        line: 1,
        titles: vec![NAME.into()],
        plugins: Vec::new(),
        round: 0,
    })
}

impl Recording {
    fn new() -> Self {
        Self {
            wishes: None,
            heard: channel(),
            asked: None,
            is_fresh: false,
            scrolls: 0.0,
            steps: Vec::new(),
            failed: None,
            lines: Vec::new(),
            took: Vec::new(),
            page: empty(),
            next: empty(),
            address: TextEdit::new(""),
            name: TextEdit::new(NAME),
            typed: TextEdit::new(""),
            pointed: None,
            over: None,
            is_checking: false,
            hides_code: false,
            problem: None,
        }
    }

    pub fn is_busy(&self) -> bool {
        self.asked.is_some()
    }

    fn ask(&mut self, ask: Ask) {
        if self.is_busy() {
            return;
        }
        let code = match &ask {
            Ask::Do(lines) => lines.join("\n"),
            Ask::Again => self.lines.iter().map(|line| &*line.code).collect::<Vec<_>>().join("\n"),
            Ask::Move => format!("await page.mouse.wheel(0, {});", std::mem::take(&mut self.scrolls).round()),
        };
        let steps = Steps { code, starts_over: std::mem::take(&mut self.is_fresh) || matches!(ask, Ask::Again) };
        let wish = serde_json::to_string(&steps).unwrap_or_default();
        if self.wishes.as_ref().is_none_or(|wishes| wishes.send(wish).is_err()) {
            self.problem = Some("Studio needs the everytest command, and it is not installed.".into());
            return;
        }
        if !matches!(ask, Ask::Move) {
            (self.pointed, self.over) = (None, None);
        }
        (self.asked, self.problem) = (Some(ask), None);
        self.took.clear();
        self.steps.clear();
        self.failed = None;
        self.next = empty();
    }

    /// The line that finds the element at `at`, up to what is done with it.
    fn finds(&self, at: usize) -> Option<String> {
        let seen = self.page.seen.as_ref()?;
        Some(format!("page.{}", words::locate(seen.lines.get(at)?, Some(at), seen)?))
    }

    fn role(&self, at: usize) -> &str {
        self.page.seen.as_ref().and_then(|seen| seen.lines.get(at)).map_or("", |line| words::element(line).0)
    }

    fn is_field(&self, at: usize) -> bool {
        matches!(self.role(at), "textbox" | "searchbox" | "combobox" | "spinbutton")
    }

    /// The line that a press on the element under the pointer would add.
    fn preview(&self) -> Option<String> {
        let at = self.pointed.filter(|_| !self.is_checking && self.over.is_none())?;
        let finds = self.finds(at)?;
        Some(if self.is_field(at) { format!("await {finds}.fill('…');") } else { format!("await {finds}.click();") })
    }

    /// The words of an element, and the check that it has them.
    fn says(&self, at: usize) -> Option<(String, &'static str)> {
        let line = self.page.seen.as_ref()?.lines.get(at)?;
        if self.is_field(at) {
            return Some((words::value(line)?, "toHaveValue"));
        }
        Some((words::element(line).1?, "toContainText"))
    }

    fn hear(&mut self, event: Event) {
        match event {
            Event::StepBegan { step, parent: 0, line: Some(line), .. } => self.steps.push((step, line)),
            Event::StepEnded { step, duration, error, .. } => {
                let line = self.steps.iter().find(|(known, _)| *known == step).map(|(_, line)| *line);
                // The engine puts two lines before them.
                if let Some(at) = line.and_then(|line| (line as usize).checked_sub(3)) {
                    self.took.resize(self.took.len().max(at + 1), 0.0);
                    self.took[at] += duration;
                    self.failed = error.or(self.failed.take());
                }
            }
            Event::Finished { problem, .. } => self.finish(problem),
            event => self.next.hear(event),
        }
    }

    fn finish(&mut self, problem: Option<String>) {
        let mut next = std::mem::replace(&mut self.next, empty());
        let said = problem.or(self.failed.take());
        let has_failed = said.is_some();
        // A page that looks the same is not told of again.
        if next.frames.is_empty() {
            next.frames = std::mem::take(&mut self.page.frames);
        }
        if next.seen.is_none() {
            next.seen = self.page.seen.take();
        }
        next.status = Status::Passed;
        self.page = next;
        self.problem = said.map(|said| said.lines().next().unwrap_or_default().to_owned());
        let asked = self.asked.take();
        match asked {
            Some(Ask::Do(codes)) => {
                // Those before the one that failed are done.
                let done = if has_failed { self.took.len().saturating_sub(1) } else { codes.len() };
                // A list to choose from is no field to type into, which only the page knows.
                if let [code] = &codes[..]
                    && has_failed
                    && let Some(choice) = words::choice(code)
                {
                    return self.ask(Ask::Do(vec![choice]));
                }
                for (at, code) in codes.into_iter().enumerate().take(done) {
                    self.lines.push(Line { code, took: self.took.get(at).copied().unwrap_or_default() });
                }
            }
            Some(Ask::Again) => {
                for (line, took) in self.lines.iter_mut().zip(&self.took) {
                    line.took = *took;
                }
            }
            Some(Ask::Move) | None => {}
        }
        if let Some(url) = self.page.seen.as_ref().and_then(|seen| seen.url.clone()).filter(|url| url.starts_with("http")) {
            self.address = TextEdit::new(url);
        }
        if self.scrolls != 0.0 {
            self.ask(Ask::Move);
        }
    }

    /// The whole file.
    pub fn source(&self) -> String {
        let mut source = format!(
            "import {{ expect, test }} from 'everytest';\n\ntest({}, async ({{ page }}) => {{\n",
            words::written(self.name.text.trim())
        );
        for line in &self.lines {
            source += &format!("  {}\n", line.code);
        }
        source + "});\n"
    }
}

/// An address as people type it.
fn address(typed: &str) -> String {
    let typed = typed.trim();
    if typed.starts_with('/') || typed.contains("://") || typed.starts_with("about:") || typed.starts_with("data:") {
        return typed.to_owned();
    }
    let host = typed.split(['/', ':']).next().unwrap_or_default();
    let is_near = host == "localhost" || host.ends_with(".localhost") || host.parse::<std::net::Ipv4Addr>().is_ok();
    format!("{}://{typed}", if is_near { "http" } else { "https" })
}

/// A file in `folder` that is not there yet, called after the test.
fn place(folder: &Path, name: &str) -> PathBuf {
    let plain: String = name.to_lowercase().chars().map(|char| if char.is_alphanumeric() { char } else { ' ' }).collect();
    let plain = plain.split_whitespace().collect::<Vec<_>>().join("-");
    let plain = if plain.is_empty() { "recorded".to_owned() } else { plain };
    let names = std::iter::once(format!("{plain}.spec.ts")).chain((2..).map(|number| format!("{plain}-{number}.spec.ts")));
    names.map(|name| folder.join(name)).find(|file| !file.exists()).unwrap_or_default()
}

impl State {
    pub fn record(&mut self) {
        let Some(root) = self.root.clone() else { return };
        self.show_mine();
        self.back_to_now();
        self.stop();
        (self.lists_runs, self.is_choosing, self.picks) = (false, false, false);
        let mut recording = Recording::new();
        let (heard, handle) = (recording.heard.0.clone(), self.handle.clone());
        recording.wishes = Some(runner::talk(&root, "recorder", move |line| {
            let _ = heard.send(line);
            if let Some(handle) = &handle {
                handle.update(|state: &mut State, _| state.hear_recorder());
            }
        }));
        self.recording = Some(recording);
    }

    pub fn hear_recorder(&mut self) {
        let Some(recording) = &mut self.recording else { return };
        while let Ok(line) = recording.heard.1.try_recv() {
            recording.take(line);
        }
    }

    /// Waits until the page has done what it was asked for.
    pub fn wait_for_recorder(&mut self) {
        let Some(recording) = &mut self.recording else { return };
        while recording.is_busy() {
            let Ok(line) = recording.heard.1.recv() else { break };
            recording.take(line);
        }
    }

    pub fn recorder(&mut self, does: impl FnOnce(&mut Recording)) {
        if let Some(recording) = &mut self.recording {
            does(recording);
        }
    }

    /// Writes the test, and has it run.
    pub fn save_recording(&mut self) {
        let Some(recording) = self.recording.as_ref().filter(|recording| !recording.lines.is_empty() && !recording.is_busy())
        else {
            return;
        };
        let folder = self.tests.first().and_then(|test| test.listed.file.parent()).or(self.project_folder());
        let Some(folder) = folder else { return };
        let file = place(folder, &recording.name.text);
        if let Err(error) = fs::write(&file, recording.source()) {
            let said = format!("{}: {error}", file.display());
            self.recorder(|recording| recording.problem = Some(said));
            return;
        }
        self.recording = None;
        self.show_new(&file);
    }
}

impl Recording {
    fn take(&mut self, line: Option<String>) {
        let Some(line) = line else {
            self.wishes = None;
            if self.asked.take().is_some() {
                self.problem = Some("The engine ended. It may be older than Studio.".into());
            }
            return;
        };
        if let Ok(event) = serde_json::from_str(&line) {
            self.hear(event);
        }
    }

    pub fn go(&mut self) {
        let to = address(&self.address.text);
        self.ask(Ask::Do(vec![format!("await page.goto({});", words::written(&to))]));
    }

    /// For pictures, as nobody moves a pointer there.
    pub fn point_at_button(&mut self) {
        let lines = self.page.seen.as_ref().map_or(&[][..], |seen| &seen.lines);
        self.pointed = lines.iter().position(|line| words::element(line).0 == "button");
    }

    pub fn check_pointed(&mut self) {
        self.over = self.pointed.map(Over::Check);
    }

    pub fn undo(&mut self) {
        if !self.is_busy() && self.lines.pop().is_some() {
            if self.lines.is_empty() {
                (self.page, self.pointed, self.over, self.problem) = (empty(), None, None, None);
                self.is_fresh = true;
            } else {
                self.ask(Ask::Again);
            }
        }
    }

    pub fn toggle_checks(&mut self) {
        (self.is_checking, self.over, self.pointed) = (!self.is_checking, None, None);
    }

    /// Leaves the innermost of what is open. False if there is nothing.
    pub fn leave(&mut self) -> bool {
        if self.over.take().is_some() {
            return true;
        }
        std::mem::take(&mut self.is_checking)
    }

    /// The pointer was pressed on the page.
    fn pressed(&mut self, tx: &mut Tx) {
        if let Some(Over::Type(_)) = self.over {
            return self.typed(false);
        }
        if self.over.take().is_some() || self.is_busy() {
            return;
        }
        let Some(at) = self.pointed else { return };
        if self.is_checking {
            self.over = Some(Over::Check(at));
        } else if self.is_field(at) {
            let value = self.says(at).map_or_else(String::new, |(value, _)| value);
            self.typed = TextEdit::new(if value == "•••" { String::new() } else { value });
            self.over = Some(Over::Type(at));
            tx.focus("typed", true);
        } else if let Some(finds) = self.finds(at) {
            self.ask(Ask::Do(vec![format!("await {finds}.click();")]));
        }
    }

    /// What was typed goes into the field.
    fn typed(&mut self, enters: bool) {
        let Some(Over::Type(at)) = self.over else { return };
        let Some(finds) = self.finds(at) else { return };
        let mut lines = vec![format!("await {finds}.fill({});", words::written(&self.typed.text))];
        if enters {
            lines.push(format!("await {finds}.press('Enter');"));
        }
        self.ask(Ask::Do(lines));
    }

    fn check(&mut self, at: usize, check: &str) {
        let Some(finds) = self.finds(at) else { return };
        self.is_checking = false;
        self.ask(Ask::Do(vec![format!("await expect({finds}).{check};")]));
    }

    fn check_says(&mut self, at: usize, says: &str) {
        let check = self.says(at).map_or("toContainText", |(_, check)| check);
        self.check(at, &format!("{check}({})", words::written(says)));
    }

    fn scroll(&mut self, dy: f32) {
        self.scrolls += dy;
        self.ask(Ask::Move);
    }
}

pub fn keys(state: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    let is = |key: char| event.is_command(key);
    let is_typing = tx.focused().is_some();
    match &event.key {
        _ if is('s') => state.save_recording(),
        _ if is('z') && !is_typing => state.recorder(Recording::undo),
        _ if is('e') => state.recorder(|recording| recording.hides_code = !recording.hides_code),
        _ if is('l') => tx.focus("address", true),
        Key::Text(key) if !is_typing && key.eq_ignore_ascii_case("c") => state.recorder(Recording::toggle_checks),
        Key::Escape => {
            tx.blur();
            return state.recording.as_mut().is_some_and(Recording::leave);
        }
        _ => return false,
    }
    true
}

pub fn view(state: &State, paint: Paint, recording: &Recording, wide: f32, high: f32, lights: f32) -> El {
    let beside = if recording.hides_code { 0.0 } else { CODE.min(wide * 0.4) };
    let stage_wide = wide - beside;
    let mut body = row().w_full().h(high - TOP).shrink();
    body = body.child(if recording.page.frames.is_empty() {
        let said = if recording.is_busy() { "Opening the page…" } else { "Type the address of a page to begin" };
        col().key("stage").size(stage_wide, high - TOP).shrink().center().fill(paint.stage).child(label(said, BODY, paint.faint))
    } else {
        stage::view(state, paint, &recording.page, stage_wide, high - TOP)
    });
    if beside > 0.0 {
        body = body.child(lines(paint, recording, beside, high - TOP));
    }
    let mut all = col().size(wide, high).child(bar(paint, recording, lights)).child(body);
    if let Some(problem) = &recording.problem {
        all = all.child(
            row()
                .key("recorder-problem")
                .role("alert")
                .label(problem.clone())
                .absolute(16.0, high - 52.0)
                .max_w(stage_wide - 32.0)
                .h(36.0)
                .px(12.0)
                .center_y()
                .radius(8.0)
                .fill(paint.panel)
                .border(1.0, paint.line)
                .shadow(8.0, 24.0, paint.shade)
                .child(label(problem.clone(), BODY, paint.red).a11y_hidden()),
        );
    }
    all
}

fn bar(paint: Paint, recording: &Recording, lights: f32) -> El {
    row()
        .key("recorder")
        .h(TOP)
        .w_full()
        .shrink()
        .pl(16.0f32.max(lights))
        .pr(10.0)
        .gap(8.0)
        .center_y()
        .window_drag()
        .child(el().size(8.0, 8.0).shrink().radius(4.0).fill(paint.red).a11y_hidden())
        .child(label("Recording", STRONG, paint.ink).shrink())
        .child(
            row().h(28.0).grow(1.0).max_w(460.0).min_w(120.0).px(10.0).ml(8.0).center_y().radius(6.0).fill(paint.up).child(
                text_input(&recording.address, BODY.lh(20.0))
                    .key("address")
                    .select_all_on_focus(true)
                    .label("The address of the page")
                    .single_line()
                    .grow(1.0)
                    .color(paint.ink)
                    .placeholder("localhost:3000", paint.faint)
                    .on_edit(|state: &mut State| &mut state.recording.as_mut().expect("it is shown").address)
                    .on_submit(|state: &mut State, tx| {
                        state.recorder(Recording::go);
                        tx.blur();
                    }),
            ),
        )
        .child(el().grow(1.0))
        .child(button(
            paint,
            "check",
            if recording.is_checking { "Click what to check" } else { "Check something" },
            None,
            "C",
            false,
            |state, _| state.recorder(Recording::toggle_checks),
        ))
        .child(button(paint, "undo", "Undo", None, "⌘Z", false, |state, _| state.recorder(Recording::undo)))
        .child(button(paint, "save", "Save the test", None, "⌘S", true, |state, _| state.save_recording()))
        .child(icon_button(
            paint,
            "code",
            if recording.hides_code { "Show the code  ⌘E" } else { "Hide the code  ⌘E" },
            Icon::Side,
            !recording.hides_code,
            |state, _| state.recorder(|recording| recording.hides_code = !recording.hides_code),
        ))
        .child(icon_button(paint, "leave", "Stop without saving", Icon::Cross, false, |state, _| state.recording = None))
}

fn lines(paint: Paint, recording: &Recording, wide: f32, high: f32) -> El {
    let mut list = col().key("lines").w_full().grow(1.0).min_h(0.0).py(8.0).scroll(ScrollSpec { stick_bottom: true });
    let preview = recording.preview();
    let shown = recording.lines.iter().map(|line| (&*line.code, Some(line.took)));
    for (at, (code, took)) in shown.chain(preview.as_deref().map(|code| (code, None))).enumerate() {
        let colours = code::colour(code);
        list = list.child(
            row()
                .key(format!("line-{at}"))
                .w_full()
                .min_h(24.0)
                .py(2.0)
                .items_start()
                .child(el().w(40.0).shrink().pr(12.0).child(row().w_full().justify_end().child(label(
                    (at + 1).to_string(),
                    MONO.lh(20.0),
                    paint.faint,
                ))))
                .child(
                    coloured(
                        paint,
                        code,
                        colours.first().map_or(&[], |line| &line[..]),
                        if took.is_some() { 1.0 } else { 0.5 },
                        None,
                    )
                    .w(wide - 40.0 - 60.0)
                    .shrink()
                    .wrap_anywhere(),
                )
                .child(row().w(60.0).shrink().pr(14.0).justify_end().child(label(
                    took.map_or_else(String::new, words::time),
                    SMALL.lh(20.0),
                    paint.faint,
                ))),
        );
    }
    col()
        .key("recorded")
        .size(wide, high)
        .shrink()
        .child(el().size(1.0, high).absolute(0.0, 0.0).fill(paint.line).a11y_hidden())
        .child(
            row().h(44.0).w_full().shrink().px(14.0).center_y().child(
                text_input(&recording.name, STRONG.lh(20.0))
                    .key("name")
                    .label("The name of the test")
                    .single_line()
                    .grow(1.0)
                    .color(paint.ink)
                    .placeholder(NAME, paint.faint)
                    .on_edit(|state: &mut State| &mut state.recording.as_mut().expect("it is shown").name),
            ),
        )
        .child(el().h(1.0).w_full().shrink().fill(paint.line).a11y_hidden())
        .child(list)
}

/// What the page in the picture hears, and what is shown over it.
pub fn marks(paint: Paint, recording: &Recording, seen: &Seen, screen: El, w: f32, room: f32) -> El {
    let Some(size) = seen.size else { return screen };
    let scale = w / size[0] as f32;
    let areas = seen.clone();
    let mut screen = screen.child(
        el().key("page")
            .label("The page. What you do here is recorded")
            .size(w, size[1] as f32 * scale)
            .absolute(0.0, 0.0)
            .cursor(if recording.is_busy() { Cursor::Default } else { Cursor::Pointer })
            .on_pointer_move_local(move |state: &mut State, event, _| {
                let at = words::at_point(&areas, f64::from(event.x / scale), f64::from(event.y / scale));
                state.recorder(|recording| recording.pointed = at.filter(|_| !recording.is_busy()));
            })
            .on_wheel(move |state: &mut State, event, _| {
                if event.dy != 0.0 && event.phase != GesturePhase::Ended {
                    state.recorder(|recording| recording.scroll(-event.dy / scale));
                }
                true
            })
            .on_press(|state: &mut State, tx: &mut Tx| state.recorder(|recording| recording.pressed(tx))),
    );
    let over = recording.over.as_ref().map(|(Over::Type(at) | Over::Check(at) | Over::Says(at))| *at);
    let Some(at) = over.or(recording.pointed) else { return screen };
    let Some(area) = seen.areas.get(at).copied().flatten() else { return screen };
    let [left, top, wide, high] = area.map(|side| side as f32 * scale);
    screen = screen.child(
        el().key("mark")
            .size(wide + 6.0, high + 6.0)
            .absolute(left - 3.0, top - 3.0)
            .radius(5.0)
            .border(1.5, paint.yellow)
            .fill(paint.yellow.alpha(0.16))
            .a11y_hidden(),
    );
    let line = seen.lines.get(at).map_or("", |line| line.trim());
    let Some(over) = &recording.over else {
        let tag_wide = (line.chars().count() as f32 * 7.4 + 20.0).min(room);
        let spare = (w - tag_wide).min(0.0) / 2.0;
        let tag_top = if top > 36.0 { top - 32.0 } else { top + high + 8.0 };
        return screen.child(
            el().key("mark-name")
                .size(tag_wide, 24.0)
                .absolute((left + wide / 2.0 - tag_wide / 2.0).clamp(spare, (w - tag_wide).max(spare)), tag_top)
                .center()
                .radius(6.0)
                .fill(paint.up)
                .shadow(4.0, 14.0, paint.shade)
                .child(label(line, SMALL.mono(), paint.ink)),
        );
    };
    // Above the element where there is no room below.
    let below = top + high + 8.0;
    let panel_top = if below + 130.0 > size[1] as f32 * scale { (top - 138.0).max(0.0) } else { below };
    let panel = |wide: f32| {
        let place = left.min(w - wide).max(0.0);
        col()
            .w(wide)
            .radius(8.0)
            .padding(6.0)
            .fill(paint.panel)
            .border(1.0, paint.line)
            .shadow(12.0, 32.0, paint.shade)
            .absolute(place, panel_top)
    };
    let field = |name: &'static str, hint: &'static str| {
        row().h(30.0).w_full().px(8.0).center_y().child(
            text_input(&recording.typed, BODY.lh(20.0))
                .key("typed")
                .select_all_on_focus(true)
                .label(name)
                .single_line()
                .grow(1.0)
                .color(paint.ink)
                .placeholder(hint, paint.faint)
                .on_edit(|state: &mut State| &mut state.recording.as_mut().expect("it is shown").typed),
        )
    };
    let hint = |said: &'static str| row().h(22.0).px(8.0).center_y().child(label(said, SMALL, paint.faint));
    let said = recording.says(at);
    screen.child(match over {
        Over::Type(_) => panel(280.0)
            .key("type")
            .child(
                row()
                    .w_full()
                    .on_key_preview(|state: &mut State, event, tx| {
                        let enters = match event.key {
                            Key::Enter => true,
                            Key::Tab => false,
                            _ => return false,
                        };
                        state.recorder(|recording| recording.typed(enters));
                        tx.blur();
                        true
                    })
                    .child(field("What to type", "What to type")),
            )
            .child(hint("Tab types it, Enter also sends it")),
        Over::Says(_) => panel(280.0)
            .key("says")
            .child(
                row()
                    .w_full()
                    .on_key_preview(move |state: &mut State, event, tx| {
                        if event.key != Key::Enter {
                            return false;
                        }
                        state.recorder(|recording| {
                            let says = recording.typed.text.clone();
                            recording.check_says(at, &says);
                        });
                        tx.blur();
                        true
                    })
                    .child(field("What it says", "What it says")),
            )
            .child(hint("Enter checks it")),
        Over::Check(_) => {
            let mut menu = panel(260.0).key("checks").role("menu").label("Check that it").child(hint("Check that it"));
            if let Some((says, _)) = said.filter(|(says, _)| !says.is_empty() && says != "•••") {
                let shown = format!("says “{says}”");
                menu = menu.child(item(paint, "says-this", shown, move |state, _| {
                    state.recorder(|recording| recording.check_says(at, &says));
                }));
            }
            menu.child(item(paint, "is-there", "is there".into(), move |state, _| {
                state.recorder(|recording| recording.check(at, "toBeVisible()"));
            }))
            .child(item(paint, "says-else", "says something else…".into(), move |state, tx| {
                state.recorder(|recording| {
                    recording.typed = TextEdit::new("");
                    recording.over = Some(Over::Says(at));
                });
                tx.focus("typed", false);
            }))
        }
    })
}

fn item(paint: Paint, key: &str, name: String, on: impl Fn(&mut State, &mut Tx) + 'static) -> El {
    press(key, name.clone(), on)
        .role("menuitem")
        .w_full()
        .h(28.0)
        .px(8.0)
        .radius(5.0)
        .hover_fill(paint.up)
        .child(row().h(28.0).w_full().center_y().a11y_hidden().child(label(name, BODY, paint.ink)))
}

/// The way in, above the tests.
pub fn entry(paint: Paint) -> El {
    press("record", "Record a test", |state, _| state.record())
        .h(28.0)
        .mx(8.0)
        .px(8.0)
        .shrink()
        .radius(6.0)
        .hover_fill(paint.up)
        .child(
            row()
                .h(28.0)
                .gap(8.0)
                .center_y()
                .a11y_hidden()
                .child(icon(Icon::Record, paint.soft))
                .child(text("Record a test").font(BODY).color(paint.soft)),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_are_taken_as_people_type_them() {
        assert_eq!(address("localhost:3000/cart"), "http://localhost:3000/cart");
        assert_eq!(address("127.0.0.1:80"), "http://127.0.0.1:80");
        assert_eq!(address(" acme.com "), "https://acme.com");
        assert_eq!(address("/cart"), "/cart");
        assert_eq!(address("http://acme.com"), "http://acme.com");
    }

    #[test]
    fn a_new_file_takes_the_place_of_none() {
        let folder = std::env::temp_dir().join(format!("everytest-place-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        assert_eq!(place(&folder, "Buys a “mug”!"), folder.join("buys-a-mug.spec.ts"));
        fs::write(folder.join("buys-a-mug.spec.ts"), "").unwrap();
        assert_eq!(place(&folder, "buys a mug"), folder.join("buys-a-mug-2.spec.ts"));
        assert_eq!(place(&folder, "?"), folder.join("recorded.spec.ts"));
        fs::remove_dir_all(&folder).unwrap();
    }
}
