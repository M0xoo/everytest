//! Colours, type, icons and the few controls that the parts of the window share.

use rune::{Color, El, LineCap, Shape, TextStyle, Tx, canvas, el, row, text};

use crate::state::State;

#[derive(Clone, Copy)]
pub struct Paint {
    pub window: Color,
    pub panel: Color,
    pub stage: Color,
    pub up: Color,
    pub chosen: Color,
    /// What stands out of `up`.
    pub raised: Color,
    pub line: Color,
    pub ink: Color,
    pub soft: Color,
    pub faint: Color,
    pub red: Color,
    pub red_back: Color,
    pub yellow: Color,
    pub text: Color,
    pub word: Color,
    pub call: Color,
    pub bar: Color,
    pub wait: Color,
    pub shade: Color,
}

impl Paint {
    pub fn new(dark: bool) -> Self {
        let of = |light: u32, night: u32| Color::srgb(if dark { night } else { light });
        let thin = |light: f32, night: f32| if dark { Color::WHITE.alpha(night) } else { Color::srgb(0).alpha(light) };
        let red = of(0xb92f27, 0xf16d63);
        Self {
            window: of(0xf2f2f3, 0x0d0e0f),
            panel: of(0xffffff, 0x151617),
            stage: of(0xf7f7f8, 0x111213),
            up: of(0xececee, 0x202123),
            chosen: of(0xe6e6e9, 0x242628),
            raised: of(0xffffff, 0x35373b),
            line: thin(0.085, 0.075),
            ink: of(0x1b1c1e, 0xececee),
            soft: of(0x54565b, 0x9fa1a6),
            faint: of(0x65676c, 0x8b8e95),
            red,
            red_back: red.alpha(if dark { 0.09 } else { 0.075 }),
            yellow: of(0xe0a800, 0xffc400),
            text: of(0x2c7a51, 0x8fc7a4),
            word: of(0x8250b8, 0xc3a3ea),
            call: of(0x2b62b5, 0x8fb4ee),
            bar: of(0xc4c6cb, 0x4a4c51),
            wait: red.alpha(if dark { 0.2 } else { 0.16 }),
            shade: Color::srgb(0).alpha(if dark { 0.5 } else { 0.16 }),
        }
    }
}

pub const BODY: TextStyle = TextStyle::new(13.0, 400.0);
pub const STRONG: TextStyle = TextStyle::new(13.0, 600.0);
pub const SMALL: TextStyle = TextStyle::new(12.0, 400.0);
pub const MONO: TextStyle = TextStyle::new(12.0, 400.0).mono();

#[derive(Clone, Copy, PartialEq)]
pub enum Icon {
    Play,
    PlayAll,
    Stop,
    Find,
    Pick,
    Phone,
    Web,
    Terminal,
    Plain,
    Tick,
    Cross,
    Down,
    Up,
    Mark,
    Right,
    Side,
    Copy,
    Eye,
    Folder,
    Person,
    Agent,
    Round,
    List,
    Tests,
    Clock,
    Pause,
    Record,
}

/// An icon of 16 points.
pub fn icon(icon: Icon, color: Color) -> El {
    let lines =
        |paths: &[&str]| paths.iter().fold(Shape::new(), |shape, path| shape.stroke_svg(path, 1.4, LineCap::Round, color));
    let shape = match icon {
        Icon::Play => Shape::new().fill_svg("M5 3.2V12.8L12.5 8Z", color),
        Icon::PlayAll => Shape::new().fill_svg("M2.6 4V12L8.4 8Z M8.4 4V12L14.2 8Z", color),
        Icon::Stop => Shape::new().fill_svg("M5 4H11A1 1 0 0 1 12 5V11A1 1 0 0 1 11 12H5A1 1 0 0 1 4 11V5A1 1 0 0 1 5 4Z", color),
        Icon::Find => lines(&["M11 7A4 4 0 1 1 3 7A4 4 0 1 1 11 7Z", "M10 10L13.2 13.2"]),
        Icon::Pick => lines(&[
            "M2.5 6V3.5A1 1 0 0 1 3.5 2.5H6M10 2.5H12.5A1 1 0 0 1 13.5 3.5V6M2.5 10V12.5A1 1 0 0 0 3.5 13.5H6",
            "M7.5 7.5L13.5 9.7L10.9 10.9L9.7 13.5Z",
        ]),
        Icon::Phone => lines(&[
            "M6.1 1.8H9.9A1.6 1.6 0 0 1 11.5 3.4V12.6A1.6 1.6 0 0 1 9.9 14.2H6.1A1.6 1.6 0 0 1 4.5 12.6V3.4A1.6 1.6 0 0 1 6.1 1.8Z",
            "M7.2 12H8.8",
        ]),
        Icon::Web => lines(&[
            "M13.7 8A5.7 5.7 0 1 1 2.3 8A5.7 5.7 0 1 1 13.7 8Z",
            "M2.3 8H13.7M8 2.3C11.3 5.7 11.3 10.3 8 13.7M8 2.3C4.7 5.7 4.7 10.3 8 13.7",
        ]),
        Icon::Terminal => lines(&[
            "M3.6 2.8H12.4A1.8 1.8 0 0 1 14.2 4.6V11.4A1.8 1.8 0 0 1 12.4 13.2H3.6A1.8 1.8 0 0 1 1.8 11.4V4.6A1.8 1.8 0 0 1 3.6 2.8Z",
            "M4.5 6L6.5 8L4.5 10M8.5 10H11.5",
        ]),
        Icon::Plain => lines(&["M4 4.5H12M4 8H12M4 11.5H9"]),
        Icon::Tick => lines(&["M4 8.4L6.7 11.1L12 5.4"]),
        Icon::Cross => lines(&["M4.8 4.8L11.2 11.2M11.2 4.8L4.8 11.2"]),
        Icon::Down => lines(&["M5 6.5L8 9.5L11 6.5"]),
        Icon::Up => lines(&["M5 9.5L8 6.5L11 9.5"]),
        Icon::Mark => lines(&["M8 3.8V9", "M8 11.9V12"]),
        Icon::Right => lines(&["M6.5 5L9.5 8L6.5 11"]),
        Icon::Side => lines(&[
            "M3.8 3H12.2A1.8 1.8 0 0 1 14 4.8V11.2A1.8 1.8 0 0 1 12.2 13H3.8A1.8 1.8 0 0 1 2 11.2V4.8A1.8 1.8 0 0 1 3.8 3Z",
            "M6.3 3V13",
        ]),
        Icon::Copy => lines(&[
            "M7.1 5.5H11.9A1.6 1.6 0 0 1 13.5 7.1V11.9A1.6 1.6 0 0 1 11.9 13.5H7.1A1.6 1.6 0 0 1 5.5 11.9V7.1A1.6 1.6 0 0 1 7.1 5.5Z",
            "M10.5 3.3A0.8 0.8 0 0 0 9.7 2.5H3.3A0.8 0.8 0 0 0 2.5 3.3V9.7A0.8 0.8 0 0 0 3.3 10.5",
        ]),
        Icon::Eye => lines(&[
            "M1.8 8C1.8 8 4 3.8 8 3.8C12 3.8 14.2 8 14.2 8C14.2 8 12 12.2 8 12.2C4 12.2 1.8 8 1.8 8Z",
            "M9.8 8A1.8 1.8 0 1 1 6.2 8A1.8 1.8 0 1 1 9.8 8Z",
        ]),
        Icon::Person => lines(&[
            "M10.4 5.4A2.4 2.4 0 1 1 5.6 5.4A2.4 2.4 0 1 1 10.4 5.4Z",
            "M3.6 13.2C3.6 10.8 5.4 9.8 8 9.8C10.6 9.8 12.4 10.8 12.4 13.2",
        ]),
        Icon::Agent => lines(&[
            "M4.6 5.4H11.4A1.8 1.8 0 0 1 13.2 7.2V11.2A1.8 1.8 0 0 1 11.4 13H4.6A1.8 1.8 0 0 1 2.8 11.2V7.2A1.8 1.8 0 0 1 4.6 5.4Z",
            "M8 5.4V2.8M6 8.6V9.8M10 8.6V9.8",
        ]),
        Icon::Round => lines(&["M13 7A5.2 5.2 0 0 0 3.6 5.2M3 9A5.2 5.2 0 0 0 12.4 10.8", "M3.4 2.6V5.4H6.2M12.6 13.4V10.6H9.8"]),
        Icon::Tests => lines(&["M3 3H6.6V6.6H3Z", "M9.4 3H13V6.6H9.4Z", "M3 9.4H6.6V13H3Z", "M9.4 9.4H13V13H9.4Z"]),
        Icon::Clock => lines(&["M13.4 8A5.4 5.4 0 1 1 2.6 8A5.4 5.4 0 1 1 13.4 8Z", "M8 5V8.2L10 9.6"]),
        Icon::Record => {
            lines(&["M13.4 8A5.4 5.4 0 1 1 2.6 8A5.4 5.4 0 1 1 13.4 8Z", "M9.6 8A1.6 1.6 0 1 1 6.4 8A1.6 1.6 0 1 1 9.6 8Z"])
        }
        Icon::Pause => lines(&["M5.8 4V12M10.2 4V12"]),
        Icon::List => lines(&["M2.8 4.2H3.2M2.8 8H3.2M2.8 11.8H3.2", "M6 4.2H13.4M6 8H13.4M6 11.8H13.4"]),
        Icon::Folder => lines(&[
            "M2 4.6A1.4 1.4 0 0 1 3.4 3.2H6L7.6 5H12.6A1.4 1.4 0 0 1 14 6.4V11.4A1.4 1.4 0 0 1 12.6 12.8H3.4A1.4 1.4 0 0 1 2 11.4Z",
        ]),
    };
    canvas(shape).size(16.0, 16.0).shrink()
}

pub fn label(said: impl Into<String>, font: TextStyle, color: Color) -> El {
    let said = said.into();
    text(said.clone()).font(font).color(color).max_lines(1).truncate().help_when_truncated(said)
}

/// The keys of a Mac in `said`, as the keyboard of this computer names them.
pub fn shortcut(said: &str) -> String {
    if cfg!(target_os = "macos") { said.into() } else { said.replace('⇧', "Shift+").replace('⌘', "Ctrl+") }
}

/// A press that also has a name for those who do not see it.
pub fn press(key: impl Into<String>, name: impl Into<String>, on: impl Fn(&mut State, &mut Tx) + 'static) -> El {
    el().key(key.into()).role("button").label(name.into()).focusable(true).keyboard_focus_only().on_press(on)
}

pub fn icon_button(
    paint: Paint,
    key: &str,
    name: &str,
    shows: Icon,
    is_on: bool,
    on: impl Fn(&mut State, &mut Tx) + 'static,
) -> El {
    let name = shortcut(name);
    let button = press(key, &*name, on).help(&*name).size(28.0, 28.0).shrink().center().radius(6.0).hover_fill(paint.up);
    let button = if is_on { button.fill(paint.up) } else { button };
    button.child(icon(shows, if is_on { paint.ink } else { paint.soft }))
}

pub fn button(
    paint: Paint,
    key: &str,
    name: &str,
    left: Option<Icon>,
    hint: &str,
    is_main: bool,
    on: impl Fn(&mut State, &mut Tx) + 'static,
) -> El {
    let (fill, ink) = if is_main { (paint.ink, paint.panel) } else { (paint.panel, paint.ink) };
    let mut button = press(key, name, on).h(26.0).shrink().px(10.0).radius(6.0).fill(fill);
    button = if is_main { button.hover(paint.panel.alpha(0.14)) } else { button.border(1.0, paint.line).hover_fill(paint.up) };
    let mut inside = row().h(26.0).center_y().gap(6.0).a11y_hidden();
    if let Some(left) = left {
        inside = inside.child(icon(left, ink));
    }
    inside = inside.child(label(name, TextStyle::new(12.5, 500.0), ink).max_w(200.0));
    if !hint.is_empty() {
        inside = inside.child(label(shortcut(hint), SMALL, ink.alpha(0.65)));
    }
    button.child(inside)
}
