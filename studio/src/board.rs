//! The page of a team: its runs, and what went wrong in the chosen one.

use everytest_protocol::studio::{Ask, Own};
use jiff::{Timestamp, ZonedDateTime};
use rune::{El, ScrollSpec, Span, SurfaceFit, TextStyle, col, el, rich, row, text, text_input};

use crate::{
    blocks, history,
    model::Look,
    pages::Stand,
    past,
    server::{Fix, Kind, Only, Problem, Run, State as Was},
    state::State,
    team::{Failure, Menu, Page, Story},
    ui::{BODY, Icon, Paint, SMALL, STRONG, button, icon, icon_button, label, press, shortcut},
    view::{EDGE, SIDE, TOP, switch},
    words,
};

/// How many tests a strip shows one by one.
const TICKS: usize = 44;
const MENU: f32 = 200.0;

pub fn view(state: &State, paint: Paint, whole: El, (width, height): (f32, f32), (lights, right): (f32, f32)) -> El {
    let side = if state.hides_side { EDGE } else { SIDE };
    let (wide, high) = (width - side - EDGE, height - 2.0 * EDGE);
    let below = high - TOP - 1.0;
    let told = (wide * 0.36).clamp(280.0, 420.0);
    let is_tests = state.team.page == Page::Tests;
    let mut middle = row().key("team-middle").size(wide, below).shrink();
    middle = if state.team.page == Page::Plugin {
        middle.child(blocks::page(state, paint, wide, below))
    } else if let Some(said) = empty(state) {
        middle.child(notice(paint, &said, wide, below))
    } else {
        middle
            .child(if is_tests {
                history::list(state, paint, wide - told - 1.0, below)
            } else {
                list(state, paint, wide - told - 1.0, below)
            })
            .child(el().size(1.0, below).shrink().fill(paint.line))
            .child(if is_tests { history::story(state, paint, told, below) } else { story(state, paint, told, below) })
    };
    let main = col()
        .key("team-main")
        .size(wide, high)
        .shrink()
        .ml(if state.hides_side { EDGE } else { 0.0 })
        .mt(EDGE)
        .radius(10.0)
        .fill(paint.panel)
        .child(bar(state, paint, (if state.hides_side { lights } else { 0.0 }, right)))
        .child(el().w_full().h(1.0).shrink().fill(paint.line))
        .child(middle)
        .child(el().size(wide, high).absolute(0.0, 0.0).radius(10.0).border(1.0, paint.line).a11y_hidden());
    let whole = if state.hides_side { whole } else { whole.child(sidebar(state, paint, height, lights)) };
    let whole = whole.child(main);
    match state.team.menu {
        Some(menu) => whole.child(choices(state, paint, menu, width)),
        None => whole,
    }
}

// --- the side ---

fn sidebar(state: &State, paint: Paint, height: f32, lights: f32) -> El {
    let team = &state.team;
    let top = row()
        .key("side-top")
        .h(TOP)
        .w_full()
        .shrink()
        .pl(lights)
        .pr(8.0)
        .center_y()
        .justify_end()
        .window_drag()
        .child(icon_button(paint, "side", "Hide the side  ⌘B", Icon::Side, false, |state, _| state.hides_side = true));
    let wanted = match team.page {
        Page::Runs => "Find a run",
        Page::Fixes => "Find a failure",
        Page::Tests => "Find a test",
        Page::Plugin => "Find on this page",
    };
    let find = row()
        .h(30.0)
        .mx(8.0)
        .px(8.0)
        .gap(8.0)
        .center_y()
        .radius(6.0)
        .shrink()
        .child(icon(Icon::Find, paint.soft))
        .child(
            text_input(&team.find, BODY.lh(20.0))
                .key("find")
                .label(wanted)
                .single_line()
                .grow(1.0)
                .color(paint.ink)
                .placeholder(wanted, paint.soft)
                .on_edit(|state: &mut State| &mut state.team.find),
        )
        .child(label(shortcut("⌘K"), SMALL, paint.faint));
    let mut parts = col().key("team-parts").w_full().px(8.0).pb(8.0).grow(1.0).min_h(0.0).scroll(ScrollSpec::default());
    let going_on = team.runs.iter().filter(|run| run.state.goes_on()).count();
    let turn = |page| {
        move |state: &mut State| {
            state.team.page = page;
            state.choose_first();
        }
    };
    let stands_in = state.replaced_by_open().filter(|_| team.page == Page::Plugin);
    // A page of a plugin may be in the place of one of ours.
    let or_other = |own: Own, ours: Box<dyn Fn(&mut State)>| {
        let other = state.stand_in(own).map(|(plugin, entry)| (plugin, entry.id.clone()));
        move |state: &mut State| match &other {
            Some((plugin, page)) => state.open_page(*plugin, Ask { page: page.clone(), at: None }),
            None => ours(state),
        }
    };
    parts = parts
        .child(part(paint, "Runs", Icon::List, (going_on, paint.faint), team.page == Page::Runs, turn(Page::Runs)))
        .child(part(
            paint,
            "To fix",
            Icon::Cross,
            (team.fixes.fixes.len(), paint.red),
            team.page == Page::Fixes || stands_in == Some(Own::Fixes),
            or_other(Own::Fixes, Box::new(turn(Page::Fixes))),
        ))
        .child(part(
            paint,
            "Tests",
            Icon::Tests,
            (0, paint.faint),
            team.page == Page::Tests || stands_in == Some(Own::Tests),
            or_other(Own::Tests, Box::new(State::show_tests)),
        ));
    parts = pages(state, paint, parts);
    let heading = |said: &str| el().pl(8.0).pt(16.0).pb(4.0).shrink().child(label(said, SMALL, paint.faint));
    if team.page == Page::Tests && team.history.tests.is_some() {
        parts = parts.child(heading("Show"));
        let all = (None, "All", Icon::Tests);
        let some = history::Only::ALL.map(|(only, name, shows)| (Some(only), name, shows));
        for (only, name, shows) in [all].into_iter().chain(some) {
            let count = (team.history.count(only), paint.faint);
            let choose = move |state: &mut State| {
                state.team.history.only = only;
                state.forget_aside();
            };
            parts = parts.child(part(paint, name, shows, count, team.history.only == only, choose));
        }
    }
    if !team.fixes.projects.is_empty() {
        parts = parts.child(heading("Projects"));
    }
    for project in &team.fixes.projects {
        let id = project.id.clone();
        let is_on = team.only.project.as_ref() == Some(&id);
        let choose = move |state: &mut State| {
            let id = id.clone();
            state.limit_team(move |only| only.project = (!is_on).then_some(id));
        };
        let fixes = team.fixes.fixes.iter().filter(|fix| fix.project == project.id).count();
        parts = parts.child(part(paint, &project.id, Icon::Folder, (fixes, paint.red), is_on, choose));
    }
    if team.page != Page::Tests && (!team.runs.is_empty() || team.only.by.is_some()) {
        parts = parts.child(heading("Started by"));
        for (name, shows, kind) in
            [("People", Icon::Person, "person"), ("Agents", Icon::Agent, "agent"), ("CI", Icon::Round, "ci")]
        {
            let is_on = team.only.by == Some(kind);
            let choose = move |state: &mut State| state.limit_team(move |only| only.by = (!is_on).then_some(kind));
            parts = parts.child(part(paint, name, shows, (0, paint.faint), is_on, choose));
        }
    }
    let places = team.places.as_deref().unwrap_or_default();
    if places.len() > 1 {
        parts = parts.child(heading("Teams"));
        for (at, place) in places.iter().enumerate() {
            let choose = move |state: &mut State| state.move_to(at);
            parts = parts.child(part(paint, &place.account.name, Icon::Person, (0, paint.faint), at == team.place, choose));
        }
    }
    let mut foot = row().h(44.0).w_full().px(16.0).gap(8.0).center_y().shrink();
    if let Some(place) = team.here() {
        foot = foot
            .child(label(&*place.account.name, BODY, paint.soft).grow(1.0).min_w(0.0))
            .child(label(place.server.host(), SMALL, paint.faint).shrink().max_w(110.0));
    }
    col()
        .key("team-side")
        .w(SIDE)
        .h(height)
        .shrink()
        .child(top)
        .child(switch(paint, true))
        .child(find)
        .child(el().h(4.0).shrink())
        .child(parts)
        .child(foot)
}

/// The pages of plugins, and the plugins that have none or do not run.
fn pages(state: &State, paint: Paint, mut parts: El) -> El {
    let open = state.pages.open.as_ref().filter(|_| state.team.page == Page::Plugin);
    for (at, plugin) in state.pages.plugins.iter().enumerate() {
        for entry in plugin.entries() {
            if entry.replaces.and_then(|own| state.stand_in(own)).is_some_and(|(of, is)| of == at && is.id == entry.id) {
                continue;
            }
            let is_on = open.is_some_and(|open| open.plugin == at && open.ask.as_ref().is_some_and(|ask| ask.page == entry.id));
            let ask = Ask { page: entry.id.clone(), at: None };
            let choose = move |state: &mut State| state.open_page(at, ask.clone());
            parts = parts.child(part(paint, &entry.name, Icon::Plain, (0, paint.faint), is_on, choose));
        }
        if plugin.entries().is_empty() && !matches!(plugin.stand, Stand::Starts) {
            let is_on = open.is_some_and(|open| open.plugin == at);
            let choose = move |state: &mut State| state.open_plugin(at);
            parts = parts.child(part(paint, plugin.short(), Icon::Mark, (0, paint.faint), is_on, choose));
        }
    }
    parts
}

fn part(
    paint: Paint,
    name: &str,
    shows: Icon,
    (count, colour): (usize, rune::Color),
    is_on: bool,
    on: impl Fn(&mut State) + 'static,
) -> El {
    let said = if count > 0 { format!("{name}, {count}") } else { name.to_owned() };
    let line = press(format!("part-{name}"), said, move |state, _| on(state))
        .checked(is_on)
        .w_full()
        .h(28.0)
        .shrink()
        .radius(6.0)
        .hover_fill(if is_on { paint.chosen } else { paint.up });
    let line = if is_on { line.fill(paint.chosen) } else { line };
    let mut inside = row().h(28.0).w_full().px(8.0).gap(8.0).center_y().a11y_hidden();
    inside = inside.child(icon(shows, paint.soft)).child(label(name, BODY, paint.ink).grow(1.0).min_w(0.0));
    if count > 0 {
        inside = inside.child(label(count.to_string(), SMALL, colour).shrink());
    }
    line.child(inside)
}

// --- the top ---

fn result(only: &Only) -> &'static str {
    match only.state {
        Some("failed") => "Failed",
        Some("passed") => "Passed",
        _ => "All results",
    }
}

fn bar(state: &State, paint: Paint, (lights, right): (f32, f32)) -> El {
    let team = &state.team;
    let mut bar =
        row().key("team-bar").h(TOP).w_full().shrink().pl(16.0f32.max(lights)).pr(right).gap(4.0).center_y().window_drag();
    if state.hides_side {
        bar =
            bar.child(icon_button(paint, "side", "Show the side  ⌘B", Icon::Side, false, |state, _| state.hides_side = false));
    }
    let title = match team.page {
        Page::Runs => "Runs",
        Page::Fixes => "To fix",
        Page::Tests => "Tests",
        Page::Plugin => return page_bar(state, paint, bar),
    };
    bar = bar.child(label(title, STRONG, paint.ink).shrink());
    let about = if team.page == Page::Tests { history::about(state) } else { String::new() };
    bar = bar.child(label(about, BODY, paint.soft).pl(8.0).grow(1.0).min_w(0.0));
    if team.page == Page::Fixes || team.here().is_none() {
        return bar;
    }
    let choice = |menu: Menu, key: &str, says: &str| {
        press(key, says, move |state, _| state.team.menu = if state.team.menu == Some(menu) { None } else { Some(menu) })
            .expanded(team.menu == Some(menu))
            .shrink()
            .max_w(MENU)
            .radius(6.0)
            .hover_fill(paint.up)
            .child(
                row()
                    .h(28.0)
                    .px(8.0)
                    .gap(6.0)
                    .center_y()
                    .a11y_hidden()
                    .child(label(says, BODY, paint.soft))
                    .child(icon(Icon::Down, paint.soft)),
            )
    };
    let branch = team.only.branch.as_deref().unwrap_or("All branches");
    bar = bar.child(choice(Menu::Branch, "branches", branch));
    if team.page == Page::Tests {
        return bar;
    }
    bar.child(choice(Menu::Result, "results", result(&team.only)))
}

fn page_bar(state: &State, paint: Paint, mut bar: El) -> El {
    let Some(open) = &state.pages.open else { return bar };
    let plugin = &state.pages.plugins[open.plugin];
    let page = open.ask.as_ref().map(|ask| &ask.page);
    let entry = plugin.entries().iter().find(|entry| Some(&entry.id) == page);
    if !open.before.is_empty() {
        bar = bar.child(button(paint, "page-back", "Back", None, "", false, |state, _| state.back_to_page()));
    }
    let title = entry.map_or(plugin.short(), |entry| &entry.name);
    bar = bar.child(label(title, STRONG, paint.ink).shrink().max_w(260.0));
    let from = if entry.is_some() { format!("from {}", plugin.short()) } else { "a plugin of this project".into() };
    bar = bar.child(label(from, BODY, paint.soft).pl(8.0).grow(1.0).min_w(0.0));
    let at = open.plugin;
    if matches!(plugin.stand, Stand::There(_)) {
        bar = bar.child(button(paint, "refuse", "Do not run it any more", None, "", false, move |state, _| state.refuse(at)));
    }
    let Some(entry) = entry else { return bar };
    let ours = entry.replaces.and_then(|own| match own {
        Own::Fixes => Some((own, "To fix")),
        Own::Tests => Some((own, "Tests")),
        Own::Machines | Own::Unknown => None,
    });
    if let Some((own, ours)) = ours {
        let is_taken = state.replaced_by_open() == Some(own);
        let says = if is_taken { format!("Put our “{ours}” back") } else { format!("Use it for “{ours}”") };
        let page = entry.id.clone();
        let take = move |state: &mut State, _: &mut rune::Tx| state.take_place(at, &page, !is_taken);
        bar = bar.child(button(paint, "take-place", &says, None, "", false, take));
    }
    bar.child(icon_button(paint, "ask-page", "Ask again", Icon::Round, false, |state, _| state.ask_page()))
}

fn choices(state: &State, paint: Paint, menu: Menu, width: f32) -> El {
    type Change = Box<dyn Fn(&mut Only)>;
    let only = &state.team.only;
    let choices: Vec<(String, bool, Change)> = match menu {
        Menu::Branch => {
            let all: (_, _, Change) = ("All branches".to_owned(), only.branch.is_none(), Box::new(|only| only.branch = None));
            let branches = state.team.branches.iter().map(|branch| {
                let to = branch.clone();
                let change: Change = Box::new(move |only| only.branch = Some(to.clone()));
                (branch.clone(), only.branch.as_ref() == Some(branch), change)
            });
            [all].into_iter().chain(branches).collect()
        }
        Menu::Result => [("All results", None), ("Failed", Some("failed")), ("Passed", Some("passed"))]
            .into_iter()
            .map(|(name, to)| (name.to_owned(), only.state == to, Box::new(move |only: &mut Only| only.state = to) as Change))
            .collect(),
    };
    let mut list = col()
        .key("team-choices")
        .role("listbox")
        .w(MENU)
        .max_h(360.0)
        .padding(4.0)
        .radius(8.0)
        .fill(paint.panel)
        .border(1.0, paint.line)
        .shadow(8.0, 28.0, paint.shade)
        .scroll(ScrollSpec::default());
    for (name, is_on, change) in choices {
        list = list.child(
            press(format!("choice-{name}"), &*name, move |state, _| state.limit_team(|only| change(only)))
                .role("option")
                .checked(is_on)
                .w_full()
                .h(28.0)
                .shrink()
                .radius(5.0)
                .hover_fill(paint.up)
                .child(
                    row()
                        .h(28.0)
                        .w_full()
                        .px(8.0)
                        .center_y()
                        .a11y_hidden()
                        .child(label(&*name, BODY, paint.ink).grow(1.0).min_w(0.0))
                        .child(if is_on { icon(Icon::Tick, paint.soft) } else { el() }),
                ),
        );
    }
    let right = if menu == Menu::Result || state.team.page == Page::Tests { 18.0 } else { 118.0 };
    el().key("choices-back")
        .w_full()
        .h_full()
        .absolute(0.0, 0.0)
        .on_press(|state: &mut State| state.team.menu = None)
        .child(list.absolute(width - MENU - right, EDGE + TOP - 4.0))
}

// --- the list ---

/// Why there is no list at all: a title, and what to do about it.
fn empty(state: &State) -> Option<(String, String)> {
    let team = &state.team;
    let said = |title: &str, more: &str| Some((title.to_owned(), more.to_owned()));
    match &team.problem {
        Some(Problem::SignedOut) => {
            return said("You are not signed in any more", "Run `everytest login` in a terminal to go on.");
        }
        // What is known already stays.
        Some(Problem::Said(why)) if team.runs.is_empty() => return said("The runs cannot be shown", why),
        _ => {}
    }
    match &team.places {
        Some(places) if places.is_empty() => {
            return said("You are not signed in", "Run `everytest login` in a terminal, and the runs of your team are here.");
        }
        _ if !team.is_known => return said("Looking for runs…", ""),
        _ => {}
    }
    if team.page == Page::Tests {
        return history::empty(state);
    }
    let is_limited = team.only != Only::default() || !team.find.text.trim().is_empty();
    match team.page {
        Page::Runs if team.found().next().is_some() => None,
        Page::Fixes if team.found_fixes().next().is_some() => None,
        _ if is_limited => said("There is none like that", ""),
        Page::Runs => said("There are no runs yet", "They come here as soon as somebody sends one to the server."),
        Page::Fixes | Page::Tests | Page::Plugin => said("Nothing to fix", "The newest run of every branch passed."),
    }
}

pub fn notice(paint: Paint, (title, more): &(String, String), wide: f32, high: f32) -> El {
    col().size(wide, high).center().child(
        col()
            .w(360.0f32.min(wide - 32.0))
            .gap(6.0)
            .child(label(&**title, STRONG, paint.ink))
            .child(text(more.clone()).font(BODY.lh(18.0)).color(paint.soft).wrap_anywhere().selectable(true)),
    )
}

fn list(state: &State, paint: Paint, wide: f32, high: f32) -> El {
    let mut list = col()
        .key("team-list")
        .role("listbox")
        .label(if state.team.page == Page::Runs { "Runs" } else { "To fix" })
        .size(wide, high)
        .shrink()
        .pb(16.0)
        .scroll(ScrollSpec::default());
    if state.team.page == Page::Fixes {
        for fix in state.team.found_fixes() {
            list = list.child(fix_row(state, paint, fix, wide));
        }
        return list;
    }
    let (going_on, over): (Vec<_>, Vec<_>) = state.team.found().partition(|run| run.state.goes_on());
    if !going_on.is_empty() {
        let waiting = going_on.iter().filter(|run| run.state == Was::Waiting).count();
        let more = match waiting {
            0 => String::new(),
            1 => "1 waits".to_owned(),
            _ => format!("{waiting} wait"),
        };
        list = list.child(heading(paint, "Going on", &more));
        for run in going_on {
            list = list.child(run_row(state, paint, run, wide));
        }
    }
    let today = ZonedDateTime::now().date();
    let mut days: Vec<(String, Vec<&Run>)> = Vec::new();
    for run in over {
        let day = run.past().day(today);
        match days.last_mut() {
            Some((last, runs)) if *last == day => runs.push(run),
            _ => days.push((day, vec![run])),
        }
    }
    let last = days.len();
    for (at, (day, runs)) in days.into_iter().enumerate() {
        let failed = runs.iter().filter(|run| run.failed > 0).count();
        // There may be more of the last day.
        let more = match (runs.len(), failed) {
            _ if state.team.more && at + 1 == last => String::new(),
            (1, 0) => "1 run".into(),
            (all, 0) => format!("{all} runs"),
            (1, _) => "1 run, failed".into(),
            (all, _) => format!("{all} runs, {failed} failed"),
        };
        list = list.child(heading(paint, &day, &more));
        for run in runs {
            list = list.child(run_row(state, paint, run, wide));
        }
    }
    if state.team.more {
        list =
            list.child(
                row()
                    .shrink()
                    .padding(16.0)
                    .child(button(paint, "older", "Older runs", None, "", false, |state, _| state.older_runs())),
            );
    }
    list
}

fn heading(paint: Paint, title: &str, more: &str) -> El {
    row()
        .key(format!("heading-{title}"))
        .w_full()
        .h(44.0)
        .shrink()
        .px(16.0)
        .pt(10.0)
        .center_y()
        .child(label(title, STRONG, paint.ink).grow(1.0))
        .child(label(more, SMALL, paint.faint).shrink())
}

pub fn line(paint: Paint, key: String, said: String, is_chosen: bool, high: f32, inside: El) -> El {
    let line = el().key(key).role("option").label(said).checked(is_chosen).w_full().h(high).shrink();
    let line = line.hover_fill(if is_chosen { paint.chosen } else { paint.up });
    let line = if is_chosen { line.fill(paint.chosen) } else { line };
    line.child(el().w_full().h(1.0).absolute(0.0, 0.0).fill(paint.line).a11y_hidden())
        .child(inside.h(high).w_full().px(16.0).gap(12.0).center_y().a11y_hidden())
}

fn result_of(run: &Run, paint: Paint) -> (Icon, String, rune::Color) {
    match run.state {
        _ if run.failed == 1 => (Icon::Cross, "1 fails".into(), paint.red),
        _ if run.failed > 1 => (Icon::Cross, format!("{} fail", run.failed), paint.red),
        Was::Passed => (Icon::Tick, format!("{} pass", run.done.saturating_sub(run.aside)), paint.soft),
        Was::Failed => (Icon::Cross, "failed".into(), paint.red),
        Was::Stopped => (Icon::Stop, "stopped".into(), paint.soft),
        Was::Refused => (Icon::Mark, "did not begin".into(), paint.soft),
        Was::Waiting => (Icon::Mark, "waits".into(), paint.soft),
        Was::Running => (Icon::Play, format!("{} of {}", run.done, run.tests), paint.soft),
        Was::Unknown => (Icon::Mark, String::new(), paint.soft),
    }
}

pub fn clock(at: u64) -> String {
    past::time(at).strftime("%H:%M").to_string()
}

/// How long it has been going on, in minutes and seconds.
fn elapsed(run: &Run) -> String {
    let now = u64::try_from(Timestamp::now().as_millisecond()).unwrap_or_default();
    let seconds = now.saturating_sub(run.started) / 1000;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

fn run_row(state: &State, paint: Paint, run: &Run, wide: f32) -> El {
    let is_chosen = state.team.story.as_ref().is_some_and(|story| story.run == run.id);
    let goes_on = run.state.goes_on();
    let (mark, result, colour) = result_of(run, paint);
    let time = if goes_on { elapsed(run) } else { clock(run.started) };
    let by = match run.by.kind {
        Kind::Person => Icon::Person,
        Kind::Agent => Icon::Agent,
        Kind::Ci => Icon::Round,
        Kind::Other => Icon::Plain,
    };
    let branch = run.branch.as_deref().unwrap_or_default();
    let what = row()
        .gap(8.0)
        .center_y()
        .min_w(0.0)
        .child(
            label(&*run.project, BODY, paint.ink)
                .shrink()
                .min_w((run.project.chars().count() as f32 * 7.0).min(wide * 0.3))
                .max_w(wide * 0.3),
        )
        .child(label(branch, BODY, paint.soft).min_w(0.0));
    let mut inside = row().child(label(run.number.to_string(), BODY, paint.faint).w(36.0).shrink());
    inside = if goes_on {
        inside.child(col().grow(1.0).min_w(0.0).gap(6.0).child(what).child(strip(run, paint)))
    } else {
        inside
            .child(row().w(104.0).shrink().gap(6.0).center_y().child(icon(mark, colour)).child(label(&*result, BODY, colour)))
            .child(what.grow(1.0))
    };
    if wide > 460.0 {
        inside = inside.child(row().w(116.0).shrink().gap(8.0).center_y().child(icon(by, paint.soft)).child(label(
            &*run.by.name,
            BODY,
            paint.soft,
        )));
    }
    if wide > 620.0 && state.team.runs.iter().any(|run| run.machine.is_some()) {
        inside = inside.child(label(run.machine.as_deref().unwrap_or_default(), BODY, paint.soft).w(84.0).shrink());
    }
    inside = inside.child(row().w(40.0).shrink().justify_end().child(label(&*time, SMALL, paint.faint)));
    let said = format!("Run {}, {result}, {} {branch}, {}, {time}", run.number, run.project, run.by.name);
    let id = run.id.clone();
    line(paint, format!("run-{}", run.id), said, is_chosen, if goes_on { 66.0 } else { 44.0 }, inside)
        .on_press(move |state: &mut State| state.choose_run(&id, None))
}

/// A tick for each test: those that passed, those that failed, and those to come.
fn strip(run: &Run, paint: Paint) -> El {
    if run.tests == 0 {
        return label(run.why.as_deref().unwrap_or("Looking for tests…"), SMALL.lh(14.0), paint.faint);
    }
    let (ticks, [failed, done]) = ticks(run.tests, [run.failed, run.done]);
    let mut strip = row().h(14.0).gap(2.0).shrink();
    for at in 0..ticks {
        let colour = match at {
            _ if at < done - failed => paint.bar,
            _ if at < done => paint.red,
            _ => paint.up,
        };
        strip = strip.child(el().size(5.0, 14.0).shrink().radius(1.5).fill(colour));
    }
    strip
}

/// How many ticks there are, and how many of them each count takes. A count that is not 0 has one at least.
fn ticks<const N: usize>(all: usize, counts: [usize; N]) -> (usize, [usize; N]) {
    let ticks = all.min(TICKS);
    (ticks, counts.map(|count| (count * ticks / all).max(count.min(1)).min(ticks)))
}

fn fix_row(state: &State, paint: Paint, fix: &Fix, wide: f32) -> El {
    let title = fix.titles.first().cloned();
    let is_chosen = state.team.story.as_ref().is_some_and(|story| story.is_about(fix));
    let said = fix.said();
    let first = said.lines().next().unwrap_or_default().to_owned();
    let tests = match (&title, fix.tests) {
        (Some(title), 1) => title.clone(),
        (_, tests) => format!("{tests} tests"),
    };
    let mut place = row().gap(8.0).center_y().child(label(&*fix.project, SMALL, paint.soft).shrink().max_w(wide * 0.3));
    if let Some(branch) = &fix.branch {
        place = place.child(label(&**branch, SMALL, paint.soft).shrink().max_w(wide * 0.3));
    }
    place = place.child(label(&*tests, SMALL, paint.faint).min_w(0.0));
    let since = past::time(fix.since);
    let day = words::day(&since, ZonedDateTime::now().date());
    let since = if day == "Today" { clock(fix.since) } else { day };
    let inside = row()
        .child(icon(Icon::Cross, paint.red))
        .child(col().grow(1.0).min_w(0.0).gap(3.0).child(label(&*first, BODY, paint.ink)).child(place))
        .child(label(format!("since {since}"), SMALL, paint.faint).shrink());
    let said = format!("{first} {tests}, {}", fix.project);
    let run = fix.run.clone();
    let key = format!("fix-{}-{}", fix.run, title.as_deref().unwrap_or_default());
    line(paint, key, said, is_chosen, 58.0, inside).on_press(move |state: &mut State| state.choose_run(&run, title.clone()))
}

// --- what went wrong ---

fn story(state: &State, paint: Paint, wide: f32, high: f32) -> El {
    let whole = col().key("story").size(wide, high).shrink();
    let (Some(story), Some(run)) = (&state.team.story, state.team.told()) else { return whole };
    let failure = story.failure();
    let mut path = row().w_full().gap(6.0).center_y().child(label(format!("Run {}", run.number), BODY, paint.soft).shrink());
    if let Some(failure) = failure {
        path = path.child(label("/", BODY, paint.faint).shrink()).child(label(&*failure.title, BODY, paint.soft).min_w(0.0));
    }
    let mut top = col().w_full().shrink().padding(18.0).gap(10.0).child(path).child(headline(paint, story, run));
    if let Some(under) = under(story, run) {
        top = top.child(text(under).font(BODY.lh(18.0)).color(paint.soft).w_full().wrap_anywhere());
    }
    if let Some(picture) = picture(state, paint, story, wide - 36.0) {
        top = top.child(picture);
    }
    let mut presses = row().gap(8.0).pt(4.0).child(button(paint, "open-run", "Open run", None, "↵", true, |state, _| {
        state.open_team_run();
    }));
    if failure.is_some() {
        let is_copied = state.copied == Some("team");
        let (says, shows) = if is_copied { ("Copied", Icon::Tick) } else { ("Copy for agent", Icon::Copy) };
        presses = presses.child(button(paint, "copy-failure", says, Some(shows), "", false, State::copy_team_failure));
    }
    let mut inside =
        col().key("story-inside").w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec::default()).child(top.child(presses));
    if !story.failures.is_empty() {
        inside = inside.child(el().w_full().h(1.0).fill(paint.line)).child(failures(paint, story, run));
    }
    if let Some(said) = blocks::about(state, paint, wide) {
        inside = inside.child(said);
    }
    let place = run.machine.clone().unwrap_or_else(|| run.by.name.clone());
    let took = run.duration.map(|duration| format!("took {}", words::time(duration)));
    whole.child(inside).child(el().w_full().h(1.0).shrink().fill(paint.line)).child(
        row()
            .w_full()
            .h(44.0)
            .shrink()
            .px(18.0)
            .center_y()
            .child(label(format!("{place}, since {}", clock(run.started)), BODY, paint.soft).grow(1.0).min_w(0.0))
            .child(label(took.unwrap_or_default(), SMALL, paint.faint).shrink()),
    )
}

/// The outcome in a sentence, with what it names marked.
fn headline(paint: Paint, story: &Story, run: &Run) -> El {
    let said = match story.failure() {
        Some(failure) => failure.said.clone(),
        None if story.is_loading && run.failed > 0 => "Looking for what went wrong…".into(),
        None => match run.state {
            Was::Passed if run.tests == 1 => "The test passed.".into(),
            Was::Passed => format!("All {} tests passed.", run.tests),
            Was::Failed => "The run failed.".into(),
            Was::Stopped => format!("It was stopped after {} of {} tests.", run.done, run.tests),
            Was::Refused => "It did not begin.".into(),
            Was::Waiting => "It has not begun yet.".into(),
            Was::Running | Was::Unknown => "Nothing failed so far.".into(),
        },
    };
    marked(paint, said)
}

/// What somebody reads first, with what it names marked.
pub fn marked(paint: Paint, said: String) -> El {
    let mut marks = Vec::new();
    let mut from = 0;
    while let Some(start) = said[from..].find('“').map(|at| from + at)
        && let Some(end) = said[start..].find('”').map(|at| start + at + '”'.len_utf8())
    {
        marks.push(Span { bg: Some(paint.yellow.alpha(0.3)), bg_pad: 2.0, ..Span::new(start, end) });
        from = end;
    }
    let font = if said.contains('\n') { TextStyle::new(14.0, 500.0).lh(20.0) } else { TextStyle::new(18.0, 600.0).lh(28.0) };
    rich(said, marks).font(font).color(paint.ink).w_full().max_lines(8).wrap_anywhere().selectable(true)
}

fn under(story: &Story, run: &Run) -> Option<String> {
    let same = story.failure().map(|failure| story.failures.iter().filter(|other| other.said == failure.said).count());
    match same {
        Some(same) if same > 1 => Some(format!("{same} tests stop here.")),
        Some(_) => None,
        None => story.problem.clone().or_else(|| run.why.clone()),
    }
}

fn picture(state: &State, paint: Paint, story: &Story, wide: f32) -> Option<El> {
    let look = story.look.as_ref()?;
    let Look::Picture { size, .. } = look else { return None };
    let scale = (wide / size[0]).min(320.0 / size[1]).min(1.0);
    let (w, h) = (size[0] * scale, size[1] * scale);
    let mut screen = el().key("team-screen").size(w, h).shrink().radius(8.0);
    if let Some(image) = state.large(look) {
        let shown = el().size(w, h).absolute(0.0, 0.0).radius(8.0).pixels_fit(image.pixels(), SurfaceFit::Fit);
        screen = screen.child(shown.role("img").label("The screen"));
    }
    Some(screen.child(el().size(w, h).absolute(0.0, 0.0).radius(8.0).border(1.0, paint.line).a11y_hidden()))
}

fn failures(paint: Paint, story: &Story, run: &Run) -> El {
    let mut list = col().w_full().shrink().px(10.0).py(10.0);
    let told = story.failure().map(|failure| &failure.test);
    for failure in &story.failures {
        list = list.child(failure_row(paint, failure, told == Some(&failure.test) && story.failures.len() > 1));
    }
    let passed = run.done.saturating_sub(run.failed + run.aside);
    let mut rest = Vec::new();
    if passed > 0 {
        rest.push(format!("{passed} pass"));
    }
    if run.aside > 0 {
        rest.push(format!("{} set aside", run.aside));
    }
    if run.tests > run.done {
        let left = if run.state.goes_on() { "to go" } else { "did not run" };
        rest.push(format!("{} {left}", run.tests - run.done));
    }
    if rest.is_empty() {
        return list;
    }
    list.child(row().h(28.0).px(8.0).gap(8.0).center_y().child(icon(Icon::Tick, paint.faint)).child(label(
        rest.join(", "),
        BODY,
        paint.soft,
    )))
}

fn failure_row(paint: Paint, failure: &Failure, is_told: bool) -> El {
    let title = failure.title.clone();
    let line = press(format!("failure-{}", failure.test), format!("{}, failed", failure.title), move |state, _| {
        state.tell_failure(Some(title.clone()));
    })
    .w_full()
    .h(28.0)
    .shrink()
    .radius(6.0)
    .hover_fill(paint.up);
    let line = if is_told { line.fill(paint.up) } else { line };
    line.child(
        row()
            .h(28.0)
            .w_full()
            .px(8.0)
            .gap(8.0)
            .center_y()
            .a11y_hidden()
            .child(icon(Icon::Cross, paint.red))
            .child(label(&*failure.title, BODY, paint.ink).grow(1.0).min_w(0.0))
            .child(label(words::time(failure.duration), SMALL, paint.faint).shrink()),
    )
}
