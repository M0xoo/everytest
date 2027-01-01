//! Draws what plugins say, as pages and next to a result.

use everytest_protocol::studio::{Action, Bar, Block, Cell, Lane, Own, Row, Target, Tone};
use rune::{Color, El, ScrollSpec, SurfaceFit, col, el, row, text};

use crate::{
    board::{clock, notice},
    history::mark,
    model::Look,
    pages::{Said, Shown, Spot, Stand, leads_out},
    server::Verdict,
    state::State,
    ui::{BODY, Icon, Paint, SMALL, STRONG, button, icon, label, press},
};

/// How many rows a list shows. Drawing more takes too long.
const MOST_ROWS: usize = 500;
const MOST_CELLS: usize = 60;
const NAME: f32 = 132.0;
const LANE: f32 = 28.0;
const END: f32 = 104.0;

/// A page of a plugin.
pub fn page(state: &State, paint: Paint, wide: f32, high: f32) -> El {
    let Some(open) = &state.pages.open else { return el().size(wide, high) };
    let plugin = &state.pages.plugins[open.plugin];
    let at = open.plugin;
    match &plugin.stand {
        Stand::Starts => return notice(paint, &(format!("{} starts…", plugin.short()), String::new()), wide, high),
        Stand::Asks(question) => {
            let more = format!("{question}\nIt runs on this computer with your rights, now and each time you open this project.");
            let yes = button(paint, "agree", "Run it", None, "", true, move |state, _| state.agree_to(at));
            return asks(paint, &format!("Run {}?", plugin.short()), &more, (wide, high), yes);
        }
        Stand::Failed(why) => {
            let again = button(paint, "start-again", "Start it again", None, "", false, move |state, _| state.start_again(at));
            return asks(paint, &format!("{} does not run", plugin.short()), why, (wide, high), again);
        }
        Stand::There(_) => {}
    }
    let mut whole = col().size(wide, high).shrink();
    if let Some(own) = state.replaced_by_open() {
        whole = whole.child(our_result(state, paint, own, wide));
    }
    let Some(ask) = &open.ask else {
        let said = format!("{} has no page", plugin.short());
        return notice(paint, &(said, "It may say something next to a failure.".into()), wide, high);
    };
    let mut inside = col().key("plugin-page").w_full().grow(1.0).min_h(0.0).py(16.0).gap(16.0).scroll(ScrollSpec::default());
    if let Some(why) = &open.problem {
        inside = inside.child(row().px(16.0).shrink().child(signed(paint, why, Tone::Bad)));
    }
    let Some(blocks) = &open.blocks else {
        let waits = || col().w_full().grow(1.0).center().child(label("Looking…", BODY, paint.soft));
        return whole.child(if open.problem.is_some() { inside } else { waits() });
    };
    let wanted = state.team.find.text.trim().to_lowercase();
    let draw = Draw { state, paint, plugin: at, spot: Spot::Page(ask.clone()), wide: wide - 32.0, wanted };
    whole.child(draw.blocks(blocks, inside, 16.0))
}

/// What plugins say about the result that is shown, apart from it and with their names.
pub fn about(state: &State, paint: Paint, wide: f32) -> Option<El> {
    let subject = state.pages.about.clone()?;
    let mut all = col().key("about").w_full().shrink();
    let mut is_empty = true;
    for Said { plugin, blocks, problem } in &state.pages.said {
        if blocks.is_empty() && problem.is_none() {
            continue;
        }
        is_empty = false;
        let name = state.pages.plugins[*plugin].short();
        let mut inside = col().key(format!("about-{plugin}")).w_full().shrink().py(12.0).gap(8.0);
        inside = inside.child(row().px(16.0).shrink().child(label(format!("From {name}"), SMALL, paint.faint)));
        if let Some(why) = problem {
            inside = inside.child(row().px(16.0).shrink().child(signed(paint, why, Tone::Quiet)));
        }
        let spot = Spot::About(subject.clone());
        let draw = Draw { state, paint, plugin: *plugin, spot, wide: wide - 32.0, wanted: String::new() };
        all = all.child(el().w_full().h(1.0).fill(paint.line)).child(draw.blocks(blocks, inside, 16.0));
    }
    (!is_empty).then_some(all)
}

/// A question or a problem, with what can be done about it.
fn asks(paint: Paint, title: &str, more: &str, (wide, high): (f32, f32), answer: El) -> El {
    let said = col()
        .gap(6.0)
        .child(label(title, STRONG, paint.ink))
        .child(text(more.to_owned()).font(BODY.lh(18.0)).color(paint.soft).wrap_anywhere().selectable(true))
        .child(row().pt(10.0).child(answer));
    col().size(wide, high).center().child(said.w(420.0f32.min(wide - 32.0)))
}

/// What the runs say, above a page that is in the place of ours: no plugin can change or hide it.
fn our_result(state: &State, paint: Paint, own: Own, wide: f32) -> El {
    let team = &state.team;
    let (said, tone) = match team.fixes.fixes.len() {
        _ if team.here().is_none() || !team.is_known => ("The results of your team are not known here.".into(), Tone::Quiet),
        0 => ("Nothing to fix: the newest run of every branch passed.".into(), Tone::Good),
        1 => ("EveryTest says: 1 to fix.".to_owned(), Tone::Bad),
        count => (format!("EveryTest says: {count} to fix."), Tone::Bad),
    };
    let to = if own == Own::Tests { Own::Tests } else { Own::Fixes };
    col()
        .key("our-result")
        .w(wide)
        .shrink()
        .child(
            row()
                .h(48.0)
                .w_full()
                .px(16.0)
                .gap(12.0)
                .center_y()
                .child(signed(paint, &said, tone).grow(1.0).min_w(0.0))
                .child(button(paint, "show-ours", "Show them", None, "", false, move |state, _| state.show_ours(to))),
        )
        .child(el().w_full().h(1.0).shrink().fill(paint.line))
}

fn colour(paint: Paint, tone: Tone) -> Color {
    match tone {
        Tone::Bad => paint.red,
        Tone::Quiet => paint.soft,
        _ => paint.ink,
    }
}

/// A sign for a tone, as a colour alone is not seen by everybody.
fn sign(paint: Paint, tone: Tone) -> Option<El> {
    match tone {
        Tone::Good => Some(icon(Icon::Tick, paint.soft)),
        Tone::Bad => Some(icon(Icon::Cross, paint.red)),
        Tone::Doubt => Some(icon(Icon::Mark, paint.yellow)),
        _ => None,
    }
}

fn signed(paint: Paint, said: &str, tone: Tone) -> El {
    let said = text(said.to_owned())
        .font(BODY.lh(18.0))
        .color(colour(paint, tone))
        .wrap_anywhere()
        .selectable(true)
        .grow(1.0)
        .min_w(0.0);
    let line = row().w_full().gap(8.0).items_start();
    match sign(paint, tone) {
        Some(sign) => line.child(el().pt(1.0).shrink().child(sign)).child(said),
        None => line.child(said),
    }
}

fn verdict(tone: Tone) -> Verdict {
    match tone {
        Tone::Good => Verdict::Passed,
        Tone::Bad => Verdict::Failed,
        Tone::Doubt => Verdict::Flaky,
        Tone::Quiet => Verdict::Skipped,
        Tone::Plain | Tone::Unknown => Verdict::Aside,
    }
}

/// Whether a press on it leads anywhere.
fn leads(open: Option<&Target>) -> Option<Target> {
    open.filter(|open| match open {
        Target::Url { url } => leads_out(url),
        Target::Run { .. } | Target::Page { .. } => true,
        Target::Unknown => false,
    })
    .cloned()
}

#[derive(Clone, Copy)]
struct Room {
    sign: bool,
    end: bool,
}

struct Draw<'a> {
    state: &'a State,
    paint: Paint,
    plugin: usize,
    spot: Spot,
    wide: f32,
    /// Only rows with this in them are shown.
    wanted: String,
}

impl Draw<'_> {
    fn blocks(&self, blocks: &[Shown], mut into: El, side: f32) -> El {
        // Buttons next to each other share a line.
        let mut presses: Option<El> = None;
        for (at, shown) in blocks.iter().enumerate() {
            if let Block::Action(action) = &shown.block {
                let line = presses.take().unwrap_or_else(|| row().px(side).gap(8.0).shrink());
                presses = Some(line.child(self.action(action)));
                continue;
            }
            if let Some(line) = presses.take() {
                into = into.child(line);
            }
            if let Some(drawn) = self.block(at, shown) {
                into = into.child(col().key(format!("block-{at}")).w_full().px(side).shrink().child(drawn));
            }
        }
        if let Some(line) = presses {
            into = into.child(line);
        }
        if let Some((done, came)) = &self.state.pages.done
            && (done.0, &done.1) == (self.plugin, &self.spot)
        {
            let (said, tone) = match came {
                Ok(said) => (said, Tone::Good),
                Err(why) => (why, Tone::Bad),
            };
            into = into.child(row().key("came").px(side).shrink().child(signed(self.paint, said, tone)));
        }
        into
    }

    fn block(&self, at: usize, shown: &Shown) -> Option<El> {
        let paint = self.paint;
        Some(match &shown.block {
            Block::Sentence { text, tone } => signed(paint, text, *tone),
            Block::List { title, rows } => self.list(at, title.as_deref(), rows),
            Block::Strip { name, cells } => row()
                .w_full()
                .gap(12.0)
                .center_y()
                .child(label(&**name, BODY, paint.ink).grow(1.0).min_w(0.0))
                .child(self.cells(cells, self.wide * 0.6)),
            Block::Lanes { start, end, lanes } => self.lanes(at, (*start, *end), lanes)?,
            Block::Picture { name, .. } => self.picture(name, shown.look.as_ref()),
            Block::Fields { fields } => {
                let mut all = col().w_full().gap(4.0);
                for field in fields.iter().take(MOST_ROWS) {
                    all = all.child(
                        row()
                            .w_full()
                            .gap(12.0)
                            .items_start()
                            .child(label(&*field.name, BODY.lh(18.0), paint.soft).w(NAME.min(self.wide * 0.4)).shrink())
                            .child(
                                text(field.text.clone())
                                    .font(BODY.lh(18.0))
                                    .color(paint.ink)
                                    .wrap_anywhere()
                                    .selectable(true)
                                    .grow(1.0)
                                    .min_w(0.0),
                            ),
                    );
                }
                all
            }
            Block::Action(_) | Block::Unknown => return None,
        })
    }

    fn list(&self, at: usize, title: Option<&str>, rows: &[Row]) -> El {
        let paint = self.paint;
        let is_wanted = |row: &&Row| {
            let more = row.more.as_deref().unwrap_or_default();
            self.wanted.is_empty() || [&*row.text, more].iter().any(|said| said.to_lowercase().contains(&self.wanted))
        };
        let found: Vec<_> = rows.iter().filter(is_wanted).collect();
        let mut list = col().w_full();
        if let Some(title) = title {
            list = list.child(label(title, STRONG, paint.ink).pb(6.0));
        }
        if found.is_empty() {
            return list.child(label(if rows.is_empty() { "Nothing" } else { "There is none like that" }, BODY, paint.soft));
        }
        // What one row has, the others leave room for, so that all are in line.
        let room = Room {
            sign: found.iter().any(|row| sign(paint, row.tone).is_some()),
            end: found.iter().any(|row| !row.cells.is_empty()) && found.iter().any(|row| row.end.is_some()),
        };
        for (number, line) in found.iter().take(MOST_ROWS).enumerate() {
            list = list.child(self.row(&format!("row-{at}-{number}"), line, room));
        }
        if found.len() > MOST_ROWS {
            let said = format!("The first {MOST_ROWS} of {}", found.len());
            list = list.child(label(said, SMALL, paint.faint).pt(8.0));
        }
        list
    }

    fn row(&self, key: &str, line: &Row, room: Room) -> El {
        let paint = self.paint;
        let high = if line.more.is_some() { 48.0 } else { 32.0 };
        let mut said = col().grow(1.0).min_w(0.0).gap(2.0).child(label(&*line.text, BODY, colour(paint, line.tone)));
        if let Some(more) = &line.more {
            said = said.child(label(&**more, SMALL, paint.soft));
        }
        let mut inside = row().h(high).w_full().gap(12.0).center_y();
        if room.sign {
            inside = inside.child(sign(paint, line.tone).unwrap_or_else(|| el().size(16.0, 16.0).shrink()));
        }
        inside = inside.child(said);
        if !line.cells.is_empty() {
            inside = inside.child(self.cells(&line.cells, self.wide * 0.4));
        }
        let end = label(line.end.as_deref().unwrap_or_default(), SMALL, paint.faint);
        if room.end {
            inside = inside.child(row().w(END.min(self.wide * 0.3)).shrink().justify_end().child(end));
        } else if line.end.is_some() {
            inside = inside.child(end.shrink().max_w(self.wide * 0.3));
        }
        let edge = el().w_full().h(1.0).absolute(0.0, 0.0).fill(paint.line).a11y_hidden();
        let Some(target) = leads(line.open.as_ref()) else {
            return el().key(key.to_owned()).w_full().h(high).shrink().child(edge).child(inside);
        };
        let plugin = self.plugin;
        let said = [Some(&line.text), line.more.as_ref(), line.end.as_ref()].into_iter().flatten();
        let said = said.map(|said| &**said).collect::<Vec<_>>().join(", ");
        press(key, said, move |state, tx| {
            if let Some(link) = state.follow(plugin, &target) {
                let _ = tx.open_url_redacted(&link);
            }
        })
        .w_full()
        .h(high)
        .shrink()
        .hover_fill(paint.up)
        .child(edge)
        .child(inside)
    }

    /// The last ones, as many as there is room for.
    fn cells(&self, cells: &[Cell], wide: f32) -> El {
        let count = cells.len().min(MOST_CELLS).min((wide / 6.0) as usize);
        let each = (wide / count.max(1) as f32).min(10.0);
        let mut strip = row().shrink().justify_end();
        for (at, cell) in cells[cells.len() - count..].iter().enumerate() {
            let shape = mark(self.paint, verdict(cell.tone), each - 2.0).absolute(0.0, 0.0);
            let drawn = match leads(cell.open.as_ref()) {
                Some(target) => {
                    let plugin = self.plugin;
                    press(format!("cell-{at}"), &*cell.name, move |state, tx| {
                        if let Some(link) = state.follow(plugin, &target) {
                            let _ = tx.open_url_redacted(&link);
                        }
                    })
                }
                None => el().key(format!("cell-{at}")).role("img").label(&*cell.name),
            };
            strip = strip.child(drawn.size(each, 16.0).shrink().help(&*cell.name).child(shape));
        }
        strip
    }

    fn lanes(&self, at: usize, (start, end): (f64, f64), lanes: &[Lane]) -> Option<El> {
        let paint = self.paint;
        let name = NAME.min(self.wide * 0.3);
        let room = self.wide - name - 12.0;
        if !(start.is_finite() && end.is_finite() && end > start && room > 0.0) {
            return None;
        }
        let place = |time: f64| (((time - start) / (end - start)).clamp(0.0, 1.0) as f32) * room;
        let times = row().w(room).justify_between().child(label(clock(start as u64), SMALL, paint.faint)).child(label(
            clock(end as u64),
            SMALL,
            paint.faint,
        ));
        let mut all = col().w_full().child(row().w_full().h(20.0).justify_end().child(times));
        for (number, lane) in lanes.iter().take(MOST_ROWS).enumerate() {
            let mut line = el().size(room, LANE).shrink();
            for (which, bar) in lane.bars.iter().take(MOST_ROWS).enumerate() {
                let from = place(bar.start);
                let wide = (place(bar.end.unwrap_or(end)) - from - 1.0).max(3.0);
                line = line.child(self.bar(format!("bar-{at}-{number}-{which}"), bar, wide).absolute(from, 4.0));
            }
            all = all.child(
                row()
                    .w_full()
                    .h(LANE)
                    .shrink()
                    .gap(12.0)
                    .center_y()
                    .child(label(&*lane.name, BODY, paint.ink).w(name).shrink())
                    .child(line)
                    .child(el().w_full().h(1.0).absolute(0.0, 0.0).fill(paint.line).a11y_hidden()),
            );
        }
        Some(all)
    }

    fn bar(&self, key: String, bar: &Bar, wide: f32) -> El {
        let paint = self.paint;
        let drawn = match leads(bar.open.as_ref()) {
            Some(target) => {
                let plugin = self.plugin;
                press(key, &*bar.name, move |state, tx| {
                    if let Some(link) = state.follow(plugin, &target) {
                        let _ = tx.open_url_redacted(&link);
                    }
                })
            }
            None => el().key(key).role("img").label(&*bar.name),
        };
        let (fill, ink) = match bar.tone {
            Tone::Bad => (paint.red, paint.panel),
            Tone::Doubt => (paint.yellow, Color::srgb(0x1b1c1e)),
            Tone::Quiet => (paint.up, paint.soft),
            _ => (paint.bar, paint.ink),
        };
        let drawn = drawn.size(wide, LANE - 8.0).radius(4.0).fill(fill).help(&*bar.name);
        if wide < 48.0 {
            return drawn;
        }
        drawn.child(row().size(wide, LANE - 8.0).px(6.0).center_y().a11y_hidden().child(label(&*bar.name, SMALL, ink).min_w(0.0)))
    }

    fn picture(&self, name: &str, look: Option<&Look>) -> El {
        let paint = self.paint;
        let Some(look @ Look::Picture { size, .. }) = look else {
            return label(format!("“{name}” is not a PNG or JPEG of at most 5 MB"), BODY, paint.soft);
        };
        let scale = (self.wide / size[0]).min(480.0 / size[1]).min(1.0);
        let (w, h) = (size[0] * scale, size[1] * scale);
        let mut shown = el().size(w, h).shrink().radius(8.0);
        if let Some(image) = self.state.large(look) {
            let image = el().size(w, h).absolute(0.0, 0.0).radius(8.0).pixels_fit(image.pixels(), SurfaceFit::Fit);
            shown = shown.child(image.role("img").label(name));
        }
        shown.child(el().size(w, h).absolute(0.0, 0.0).radius(8.0).border(1.0, paint.line).a11y_hidden())
    }

    fn action(&self, action: &Action) -> El {
        let (paint, plugin) = (self.paint, self.plugin);
        let pages = &self.state.pages;
        let is_it = |button: &Option<(usize, Spot, String)>| {
            button.as_ref().is_some_and(|(of, spot, id)| *of == plugin && *spot == self.spot && *id == action.id)
        };
        let on =
            |spot: Spot, action: Action| move |state: &mut State, _: &mut rune::Tx| state.press_action(plugin, &spot, &action);
        let key = format!("action-{plugin}-{}", action.id);
        if is_it(&pages.doing) {
            return button(paint, &key, &format!("{}…", action.name), None, "", false, |_, _| {}).disabled(true);
        }
        let go = button(paint, &key, &action.name, None, "", is_it(&pages.sure), on(self.spot.clone(), action.clone()));
        let Some(question) = action.sure.as_ref().filter(|_| is_it(&pages.sure)) else { return go };
        row()
            .gap(8.0)
            .center_y()
            .shrink()
            .child(text(question.clone()).font(BODY).color(paint.ink).wrap_anywhere().max_w((self.wide - 200.0).max(80.0)))
            .child(go)
            .child(button(paint, "not-sure", "Cancel", None, "", false, |state, _| state.pages.sure = None))
    }
}
