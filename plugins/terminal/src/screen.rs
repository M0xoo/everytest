//! What a terminal shows: a grid of cells that programs draw on with control sequences, as xterm understands them.

use std::collections::BTreeSet;

use serde::Serialize;
use unicode_width::UnicodeWidthChar;

use crate::parser::{Params, Parser, Token};

/// Lines kept after they left the screen at the top.
const MOST_HISTORY: usize = 50_000;
const TAB: usize = 8;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum Color {
    #[default]
    Default,
    /// One of the 256 of the palette.
    Palette(u8),
    Rgb(u8, u8, u8),
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Style {
    pub color: Color,
    pub background: Color,
    pub bold: bool,
    pub dim: bool,
    pub italic: bool,
    pub underline: bool,
    pub blink: bool,
    pub inverse: bool,
    pub hidden: bool,
    pub strikethrough: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cell {
    pub character: char,
    /// Accents and joined parts, drawn over the character.
    marks: Option<Box<str>>,
    pub style: Style,
    /// The right half of the wide character before it.
    pub is_covered: bool,
    /// Nothing was printed here, not even a space.
    pub is_empty: bool,
}

impl Cell {
    fn blank(style: Style) -> Self {
        // Erased cells only keep the background.
        let style = Style { background: style.background, ..Style::default() };
        Self { character: ' ', marks: None, style, is_covered: false, is_empty: true }
    }

    pub fn push_to(&self, text: &mut String) {
        if !self.is_covered {
            text.push(self.character);
            text.extend(self.marks.as_deref());
        }
    }
}

#[derive(Debug, Clone)]
pub struct Row {
    pub cells: Vec<Cell>,
    /// The text goes on in the next row, as it did not fit.
    pub is_wrapped: bool,
}

impl Row {
    fn blank(columns: usize, style: Style) -> Self {
        Self { cells: vec![Cell::blank(style); columns], is_wrapped: false }
    }

    pub fn text(&self) -> String {
        let mut text = String::with_capacity(self.cells.len());
        self.cells.iter().for_each(|cell| cell.push_to(&mut text));
        text
    }
}

#[derive(Debug, Clone, Copy, Default)]
struct Cursor {
    row: usize,
    column: usize,
    /// The last column was written: the next character goes to the next row.
    is_past_end: bool,
    style: Style,
    /// Whether each of the two character sets draws lines, and which of them is used.
    draws_lines: [bool; 2],
    charset: usize,
}

/// What a program asked for besides characters.
#[derive(Debug, Clone, Copy)]
#[expect(clippy::struct_excessive_bools, reason = "they are independent switches")]
pub struct Modes {
    pub application_cursor: bool,
    pub bracketed_paste: bool,
    pub cursor_visible: bool,
    pub mouse: Mouse,
    pub focus_events: bool,
    /// Mouse events in a form that has no upper limit.
    pub sgr_mouse: bool,
    /// The program is in the middle of drawing.
    pub is_drawing: bool,
    wraps: bool,
    inserts: bool,
    origin: bool,
    line_feed_returns: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Mouse {
    Off,
    Clicks,
    Drags,
    Moves,
}

const FIRST_MODES: Modes = Modes {
    application_cursor: false,
    bracketed_paste: false,
    cursor_visible: true,
    mouse: Mouse::Off,
    focus_events: false,
    sgr_mouse: false,
    is_drawing: false,
    wraps: true,
    inserts: false,
    origin: false,
    line_feed_returns: false,
};

#[derive(Clone)]
pub struct Screen {
    parser: Parser,
    columns: usize,
    rows: Vec<Row>,
    /// The first and the last row that scroll.
    region: (usize, usize),
    cursor: Cursor,
    saved: Cursor,
    /// The ordinary screen, while a program uses the other one.
    ordinary: Option<(Vec<Row>, Cursor)>,
    history: Vec<Row>,
    tabs: BTreeSet<usize>,
    pub modes: Modes,
    pub title: String,
    last_printed: Option<char>,
    /// Answers to what the program asked the terminal.
    pub replies: Vec<u8>,
}

impl Screen {
    pub fn new(columns: usize, rows: usize) -> Self {
        Self {
            parser: Parser::default(),
            columns,
            rows: vec![Row::blank(columns, Style::default()); rows],
            region: (0, rows - 1),
            cursor: Cursor::default(),
            saved: Cursor::default(),
            ordinary: None,
            history: Vec::new(),
            tabs: (0..columns).step_by(TAB).collect(),
            modes: FIRST_MODES,
            title: String::new(),
            last_printed: None,
            replies: Vec::new(),
        }
    }

    pub fn feed(&mut self, bytes: &[u8]) {
        let mut parser = std::mem::take(&mut self.parser);
        parser.feed(bytes, |token| self.apply(token));
        self.parser = parser;
    }

    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    pub fn is_alternate(&self) -> bool {
        self.ordinary.is_some()
    }

    /// The row and the column of the cursor, from 0.
    pub fn cursor(&self) -> (usize, usize) {
        (self.cursor.row, self.cursor.column)
    }

    /// The rows as lines of text, without the empty ones at the end.
    pub fn lines(&self) -> Vec<String> {
        without_end(self.rows.iter().map(|row| row.text().trim_end().to_owned()).collect())
    }

    /// Everything printed that is still known, with lines whole that were broken to fit.
    pub fn output(&self) -> String {
        let mut lines = Vec::new();
        let mut line = String::new();
        let screen = self.ordinary.as_ref().map_or(&self.rows, |(rows, _)| rows);
        for row in self.history.iter().chain(screen) {
            line.push_str(&row.text());
            if !row.is_wrapped {
                line.truncate(line.trim_end().len());
                lines.push(std::mem::take(&mut line));
            }
        }
        without_end(lines).join("\n")
    }

    pub fn resize(&mut self, columns: usize, rows: usize) {
        let fit = |lines: &mut Vec<Row>, cursor: &mut Cursor, history: Option<&mut Vec<Row>>| {
            // Rows below the cursor go first, then those at the top.
            let surplus = lines.len().saturating_sub(rows);
            let below = surplus.min(lines.len() - 1 - cursor.row);
            lines.truncate(lines.len() - below);
            let above = lines.drain(..surplus - below);
            match history {
                Some(history) => history.extend(above),
                None => drop(above),
            }
            cursor.row -= surplus - below;
            lines.resize(rows, Row::blank(columns, Style::default()));
            for row in lines {
                row.cells.resize(columns, Cell::blank(Style::default()));
            }
            cursor.column = cursor.column.min(columns - 1);
            cursor.is_past_end = false;
        };
        match &mut self.ordinary {
            Some((ordinary, cursor)) => {
                fit(ordinary, cursor, Some(&mut self.history));
                fit(&mut self.rows, &mut self.cursor, None);
            }
            None => fit(&mut self.rows, &mut self.cursor, Some(&mut self.history)),
        }
        self.saved.row = self.saved.row.min(rows - 1);
        self.saved.column = self.saved.column.min(columns - 1);
        self.tabs.extend((self.columns.next_multiple_of(TAB)..columns).step_by(TAB));
        self.columns = columns;
        self.region = (0, rows - 1);
    }

    // --- drawing ---

    fn apply(&mut self, token: Token) {
        match token {
            Token::Print(character) => self.print(character),
            Token::Control(byte) => self.control(byte),
            Token::Escape { between, last } => self.escape(&between, last),
            Token::Csi { prefix, params, between, last } => self.sequence(prefix, &params, &between, last),
            Token::Osc(text) => self.request(&text),
        }
    }

    fn row(&mut self) -> &mut Row {
        &mut self.rows[self.cursor.row]
    }

    fn print(&mut self, character: char) {
        let character = if self.cursor.draws_lines[self.cursor.charset] { line_drawing(character) } else { character };
        let width = character.width().unwrap_or(0);
        if width == 0 {
            self.add_mark(character);
            return;
        }
        if self.cursor.is_past_end || self.cursor.column + width > self.columns {
            if self.modes.wraps {
                self.row().is_wrapped = true;
                self.cursor.column = 0;
                self.cursor.is_past_end = false;
                self.line_feed();
            } else {
                self.cursor.column = self.columns.saturating_sub(width);
            }
        }
        let (column, style) = (self.cursor.column, self.cursor.style);
        if self.modes.inserts {
            self.insert_cells(width);
        }
        self.split_wide(column);
        self.split_wide(column + width);
        let cells = &mut self.rows[self.cursor.row].cells;
        cells[column] = Cell { character, marks: None, style, is_covered: false, is_empty: false };
        if width == 2 && column + 1 < cells.len() {
            cells[column + 1] = Cell { character: ' ', marks: None, style, is_covered: true, is_empty: false };
        }
        self.last_printed = Some(character);
        if column + width >= self.columns {
            self.cursor.column = self.columns - 1;
            self.cursor.is_past_end = true;
        } else {
            self.cursor.column += width;
        }
    }

    /// Half of a wide character cannot stay when the other half is drawn over.
    fn split_wide(&mut self, column: usize) {
        let cells = &mut self.row().cells;
        if column > 0 && cells.get(column).is_some_and(|cell| cell.is_covered) {
            for cell in &mut cells[column - 1..=column] {
                *cell = Cell { character: ' ', marks: None, is_covered: false, ..cell.clone() };
            }
        }
    }

    fn add_mark(&mut self, mark: char) {
        let column = if self.cursor.is_past_end { Some(self.cursor.column) } else { self.cursor.column.checked_sub(1) };
        let Some(mut column) = column else { return };
        let cells = &mut self.row().cells;
        if cells[column].is_covered {
            column -= 1;
        }
        let known = cells[column].marks.take().unwrap_or_default();
        cells[column].marks = Some(format!("{known}{mark}").into());
    }

    fn control(&mut self, byte: u8) {
        match byte {
            0x08 => self.move_to(self.cursor.row, self.cursor.column.saturating_sub(1)),
            b'\t' => {
                let next = self.tabs.range(self.cursor.column + 1..).next().copied();
                self.move_to(self.cursor.row, next.unwrap_or(self.columns - 1));
            }
            b'\n' | 0x0b | 0x0c => {
                if self.modes.line_feed_returns {
                    self.cursor.column = 0;
                }
                self.cursor.is_past_end = false;
                self.line_feed();
            }
            b'\r' => self.move_to(self.cursor.row, 0),
            0x0e => self.cursor.charset = 1,
            0x0f => self.cursor.charset = 0,
            _ => {}
        }
    }

    fn escape(&mut self, between: &[u8], last: u8) {
        match (between, last) {
            ([], b'7') => self.saved = self.cursor,
            ([], b'8') => self.cursor = self.saved,
            ([], b'D') => self.line_feed(),
            ([], b'E') => {
                self.cursor.column = 0;
                self.line_feed();
            }
            ([], b'M') => {
                self.cursor.is_past_end = false;
                if self.cursor.row == self.region.0 {
                    self.scroll_down(self.region.0, 1);
                } else {
                    self.cursor.row = self.cursor.row.saturating_sub(1);
                }
            }
            ([], b'H') => drop(self.tabs.insert(self.cursor.column)),
            ([], b'c') => {
                let history = std::mem::take(&mut self.history);
                *self = Self { history, replies: std::mem::take(&mut self.replies), ..Self::new(self.columns, self.rows.len()) };
            }
            ([b'('], set) => self.cursor.draws_lines[0] = set == b'0',
            ([b')'], set) => self.cursor.draws_lines[1] = set == b'0',
            ([b'#'], b'8') => {
                for cell in self.rows.iter_mut().flat_map(|row| &mut row.cells) {
                    *cell = Cell { character: 'E', is_empty: false, ..Cell::blank(Style::default()) };
                }
            }
            _ => {}
        }
    }

    fn sequence(&mut self, prefix: Option<u8>, params: &Params, between: &[u8], last: u8) {
        let count = params.count(0);
        let (row, column) = (self.cursor.row, self.cursor.column);
        match (prefix, between, last) {
            (None, [], b'A') => {
                let top = if row >= self.region.0 { self.region.0 } else { 0 };
                self.move_to(row.saturating_sub(count).max(top), column);
            }
            (None, [], b'B' | b'e') => {
                let bottom = if row <= self.region.1 { self.region.1 } else { self.rows.len() - 1 };
                self.move_to((row + count).min(bottom), column);
            }
            (None, [], b'C' | b'a') => self.move_to(row, column + count),
            (None, [], b'D') => self.move_to(row, column.saturating_sub(count)),
            (None, [], b'E') => self.move_to(row + count, 0),
            (None, [], b'F') => self.move_to(row.saturating_sub(count), 0),
            (None, [], b'G' | b'`') => self.move_to(row, count - 1),
            (None, [], b'H' | b'f') => {
                let top = if self.modes.origin { self.region.0 } else { 0 };
                self.move_to(top + count - 1, params.count(1) - 1);
            }
            (None, [], b'd') => self.move_to(count - 1, column),
            (None, [], b'J') => self.erase_display(params.get(0).unwrap_or(0)),
            (None, [], b'K') => match params.get(0).unwrap_or(0) {
                0 => self.erase(row, column, self.columns),
                1 => self.erase(row, 0, column + 1),
                _ => self.erase(row, 0, self.columns),
            },
            (None, [], b'X') => self.erase(row, column, column + count),
            (None, [], b'@') => self.insert_cells(count),
            (None, [], b'P') => {
                self.split_wide(column);
                self.split_wide(column + count);
                let (blank, columns) = (Cell::blank(self.cursor.style), self.columns);
                let cells = &mut self.row().cells;
                cells.drain(column..(column + count).min(columns));
                cells.resize(columns, blank);
                self.cursor.is_past_end = false;
            }
            (None, [], b'L') if (self.region.0..=self.region.1).contains(&row) => self.scroll_down(row, count),
            (None, [], b'M') if (self.region.0..=self.region.1).contains(&row) => self.scroll_up(row, count),
            (None, [], b'S') => self.scroll_up(self.region.0, count),
            (None, [], b'T') => self.scroll_down(self.region.0, count),
            (None, [], b'I') => (0..count.min(self.columns)).for_each(|_| self.control(b'\t')),
            (None, [], b'Z') => {
                let before = self.tabs.range(..column).rev().nth(count - 1).copied();
                self.move_to(row, before.unwrap_or(0));
            }
            (None, [], b'b') => {
                if let Some(character) = self.last_printed {
                    (0..count.min(self.columns * self.rows.len())).for_each(|_| self.print(character));
                }
            }
            (None, [], b'g') => match params.get(0).unwrap_or(0) {
                0 => drop(self.tabs.remove(&column)),
                3 => self.tabs.clear(),
                _ => {}
            },
            (None, [], b'm') => self.cursor.style.apply(params),
            (None, [], b'r') => {
                let bottom = params.get(1).filter(|bottom| *bottom > 0).map_or(self.rows.len(), usize::from).min(self.rows.len());
                if count < bottom {
                    self.region = (count - 1, bottom - 1);
                    self.move_to(if self.modes.origin { count - 1 } else { 0 }, 0);
                }
            }
            (None, [], b's') => self.saved = self.cursor,
            (None, [], b'u') => self.cursor = self.saved,
            (None, [], b'h' | b'l') => match params.get(0) {
                Some(4) => self.modes.inserts = last == b'h',
                Some(20) => self.modes.line_feed_returns = last == b'h',
                _ => {}
            },
            (Some(b'?'), [], b'h' | b'l') => {
                for mode in params.0.iter().filter_map(|param| *param.first()?) {
                    self.switch(mode, last == b'h');
                }
            }
            (None, [], b'n') => match params.get(0) {
                Some(5) => self.replies.extend(b"\x1b[0n"),
                Some(6) => self.replies.extend(format!("\x1b[{};{}R", row + 1, column + 1).bytes()),
                _ => {}
            },
            (None, [], b'c') => self.replies.extend(b"\x1b[?62;22c"),
            (Some(b'>'), [], b'c') => self.replies.extend(b"\x1b[>1;0;0c"),
            (Some(b'?'), [b'$'], b'p') => {
                let mode = params.get(0).unwrap_or(0);
                let state = self.is_on(mode).map_or(0, |is_on| if is_on { 1 } else { 2 });
                self.replies.extend(format!("\x1b[?{mode};{state}$y").bytes());
            }
            (None, [], b't') if params.get(0) == Some(18) => {
                self.replies.extend(format!("\x1b[8;{};{}t", self.rows.len(), self.columns).bytes());
            }
            (None, [b'!'], b'p') => {
                self.modes = FIRST_MODES;
                self.region = (0, self.rows.len() - 1);
                self.cursor.style = Style::default();
                self.cursor.draws_lines = [false; 2];
            }
            _ => {}
        }
    }

    fn request(&mut self, text: &str) {
        let (command, rest) = text.split_once(';').unwrap_or((text, ""));
        match (command, rest) {
            ("0" | "2", title) => title.clone_into(&mut self.title),
            // Programs choose their theme by these.
            ("10", "?") => self.replies.extend(b"\x1b]10;rgb:ffff/ffff/ffff\x1b\\"),
            ("11", "?") => self.replies.extend(b"\x1b]11;rgb:0000/0000/0000\x1b\\"),
            _ => {}
        }
    }

    fn is_on(&self, mode: u16) -> Option<bool> {
        Some(match mode {
            1 => self.modes.application_cursor,
            6 => self.modes.origin,
            7 => self.modes.wraps,
            25 => self.modes.cursor_visible,
            1000 => self.modes.mouse == Mouse::Clicks,
            1002 => self.modes.mouse == Mouse::Drags,
            1003 => self.modes.mouse == Mouse::Moves,
            1004 => self.modes.focus_events,
            1006 => self.modes.sgr_mouse,
            47 | 1047 | 1049 => self.is_alternate(),
            2004 => self.modes.bracketed_paste,
            2026 => self.modes.is_drawing,
            _ => return None,
        })
    }

    fn switch(&mut self, mode: u16, on: bool) {
        let mouse = |kind| if on { kind } else { Mouse::Off };
        match mode {
            1 => self.modes.application_cursor = on,
            6 => {
                self.modes.origin = on;
                self.move_to(if on { self.region.0 } else { 0 }, 0);
            }
            7 => self.modes.wraps = on,
            25 => self.modes.cursor_visible = on,
            1000 => self.modes.mouse = mouse(Mouse::Clicks),
            1002 => self.modes.mouse = mouse(Mouse::Drags),
            1003 => self.modes.mouse = mouse(Mouse::Moves),
            1004 => self.modes.focus_events = on,
            1006 => self.modes.sgr_mouse = on,
            2004 => self.modes.bracketed_paste = on,
            2026 => self.modes.is_drawing = on,
            1048 => {
                if on {
                    self.saved = self.cursor;
                } else {
                    self.cursor = self.saved;
                }
            }
            47 | 1047 | 1049 => self.show_alternate(on),
            _ => {}
        }
    }

    fn show_alternate(&mut self, on: bool) {
        if on && self.ordinary.is_none() {
            let blank = vec![Row::blank(self.columns, Style::default()); self.rows.len()];
            self.ordinary = Some((std::mem::replace(&mut self.rows, blank), self.cursor));
        } else if !on && let Some((rows, cursor)) = self.ordinary.take() {
            self.rows = rows;
            self.cursor = cursor;
            self.region = (0, self.rows.len() - 1);
        }
    }

    // --- moving ---

    fn move_to(&mut self, row: usize, column: usize) {
        let bottom = if self.modes.origin { self.region.1 } else { self.rows.len() - 1 };
        self.cursor.row = row.min(bottom);
        self.cursor.column = column.min(self.columns - 1);
        self.cursor.is_past_end = false;
    }

    fn line_feed(&mut self) {
        if self.cursor.row == self.region.1 {
            self.scroll_up(self.region.0, 1);
        } else {
            self.cursor.row = (self.cursor.row + 1).min(self.rows.len() - 1);
        }
    }

    /// Moves the rows from `top` to the end of the region up, and blank ones in at the end.
    fn scroll_up(&mut self, top: usize, count: usize) {
        let bottom = self.region.1;
        let count = count.min(bottom + 1 - top);
        let gone = self.rows.drain(top..top + count);
        if top == 0 && self.ordinary.is_none() {
            self.history.extend(gone);
            let surplus = self.history.len().saturating_sub(MOST_HISTORY);
            self.history.drain(..surplus);
        } else {
            drop(gone);
        }
        let blank = Row::blank(self.columns, self.cursor.style);
        self.rows.splice(bottom + 1 - count..bottom + 1 - count, vec![blank; count]);
    }

    fn scroll_down(&mut self, top: usize, count: usize) {
        let bottom = self.region.1;
        let count = count.min(bottom + 1 - top);
        self.rows.drain(bottom + 1 - count..=bottom);
        let blank = Row::blank(self.columns, self.cursor.style);
        self.rows.splice(top..top, vec![blank; count]);
    }

    fn insert_cells(&mut self, count: usize) {
        let (column, columns) = (self.cursor.column, self.columns);
        self.split_wide(column);
        let blank = Cell::blank(self.cursor.style);
        let cells = &mut self.row().cells;
        cells.splice(column..column, vec![blank; count.min(columns - column)]);
        cells.truncate(columns);
    }

    // --- erasing ---

    fn erase(&mut self, row: usize, from: usize, to: usize) {
        let to = to.min(self.columns);
        if row == self.cursor.row {
            self.split_wide(from);
            self.split_wide(to);
        }
        let row = &mut self.rows[row];
        row.cells[from..to].fill(Cell::blank(self.cursor.style));
        if to == self.columns {
            row.is_wrapped = false;
        }
    }

    fn erase_display(&mut self, what: u16) {
        let (row, column) = (self.cursor.row, self.cursor.column);
        match what {
            0 => {
                self.erase(row, column, self.columns);
                (row + 1..self.rows.len()).for_each(|row| self.erase(row, 0, self.columns));
            }
            1 => {
                (0..row).for_each(|row| self.erase(row, 0, self.columns));
                self.erase(row, 0, column + 1);
            }
            2 => (0..self.rows.len()).for_each(|row| self.erase(row, 0, self.columns)),
            3 => self.history.clear(),
            _ => {}
        }
    }
}

impl Style {
    fn apply(&mut self, params: &Params) {
        if params.0.is_empty() {
            *self = Self::default();
        }
        let mut rest = params.0.iter();
        while let Some(param) = rest.next() {
            match param.first().copied().flatten().unwrap_or(0) {
                0 => *self = Self::default(),
                1 => self.bold = true,
                2 => self.dim = true,
                3 => self.italic = true,
                4 => self.underline = param.get(1) != Some(&Some(0)),
                5 | 6 => self.blink = true,
                7 => self.inverse = true,
                8 => self.hidden = true,
                9 => self.strikethrough = true,
                21 => self.underline = true,
                22 => (self.bold, self.dim) = (false, false),
                23 => self.italic = false,
                24 => self.underline = false,
                25 => self.blink = false,
                27 => self.inverse = false,
                28 => self.hidden = false,
                29 => self.strikethrough = false,
                code @ (30..=37 | 90..=97) => self.color = palette(code, 30),
                code @ (40..=47 | 100..=107) => self.background = palette(code, 40),
                39 => self.color = Color::Default,
                49 => self.background = Color::Default,
                code @ (38 | 48 | 58) => {
                    let color = if param.len() > 1 { joined_color(param) } else { separate_color(&mut rest) };
                    match (code, color) {
                        (38, Some(color)) => self.color = color,
                        (48, Some(color)) => self.background = color,
                        _ => {}
                    }
                }
                _ => {}
            }
        }
    }
}

/// The colour of codes such as 31 or 91, the bright ones being the second eight.
fn palette(code: u16, first: u16) -> Color {
    let index = if code >= 90 { code - first - 60 + 8 } else { code - first };
    Color::Palette(u8::try_from(index).unwrap_or(0))
}

fn byte(value: Option<u16>) -> u8 {
    u8::try_from(value.unwrap_or(0)).unwrap_or(u8::MAX)
}

/// `38:5:n`, `38:2:r:g:b`, or `38:2:space:r:g:b`.
fn joined_color(param: &[Option<u16>]) -> Option<Color> {
    match param {
        [_, Some(5), index, ..] => Some(Color::Palette(byte(*index))),
        [_, Some(2), r, g, b] | [_, Some(2), _, r, g, b, ..] => Some(Color::Rgb(byte(*r), byte(*g), byte(*b))),
        _ => None,
    }
}

/// `38;5;n` or `38;2;r;g;b`.
fn separate_color<'a>(rest: &mut impl Iterator<Item = &'a Vec<Option<u16>>>) -> Option<Color> {
    let mut next = || byte(rest.next().and_then(|param| param.first().copied().flatten()));
    match next() {
        5 => Some(Color::Palette(next())),
        2 => Some(Color::Rgb(next(), next(), next())),
        _ => None,
    }
}

/// The characters old programs draw boxes with.
fn line_drawing(character: char) -> char {
    const LINES: [char; 31] = [
        '◆', '▒', '␉', '␌', '␍', '␊', '°', '±', '␤', '␋', '┘', '┐', '┌', '└', '┼', '⎺', '⎻', '─', '⎼', '⎽', '├', '┤', '┴', '┬',
        '│', '≤', '≥', 'π', '≠', '£', '·',
    ];
    u8::try_from(character).ok().and_then(|byte| LINES.get(usize::from(byte.checked_sub(b'`')?))).copied().unwrap_or(character)
}

fn without_end(mut lines: Vec<String>) -> Vec<String> {
    let used = lines.iter().rposition(|line| !line.is_empty()).map_or(0, |last| last + 1);
    lines.truncate(used);
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(columns: usize, rows: usize, printed: &str) -> Screen {
        let mut screen = Screen::new(columns, rows);
        screen.feed(printed.as_bytes());
        screen
    }

    #[test]
    fn wraps_only_when_more_comes() {
        let mut full = screen(4, 3, "abcd");
        assert_eq!(full.cursor(), (0, 3));
        full.feed(b"\r\nx");
        assert_eq!(full.lines(), ["abcd", "x"]);
        let wrapped = screen(4, 3, "abcdef");
        assert_eq!(wrapped.lines(), ["abcd", "ef"]);
        assert_eq!(wrapped.output(), "abcdef");
    }

    #[test]
    fn keeps_what_scrolled_away() {
        let screen = screen(5, 2, "one\r\ntwo\r\nthree\r\nfour");
        assert_eq!(screen.lines(), ["three", "four"]);
        assert_eq!(screen.output(), "one\ntwo\nthree\nfour");
    }

    #[test]
    fn scrolls_a_region_alone() {
        let screen = screen(5, 4, "a\r\nb\r\nc\r\nd\x1b[2;3r\x1b[3;1H\nx");
        assert_eq!(screen.lines(), ["a", "c", "x", "d"]);
        assert!(screen.history.is_empty());
    }

    #[test]
    fn inserts_and_deletes() {
        assert_eq!(screen(6, 3, "abcdef\x1b[1;2H\x1b[2P").lines(), ["adef"]);
        assert_eq!(screen(6, 3, "abcdef\x1b[1;2H\x1b[2@").lines(), ["a  bcd"]);
        assert_eq!(screen(6, 3, "a\r\nb\r\nc\x1b[1;1H\x1b[L").lines(), ["", "a", "b"]);
        assert_eq!(screen(6, 3, "a\r\nb\r\nc\x1b[1;1H\x1b[M").lines(), ["b", "c"]);
        assert_eq!(screen(6, 3, "abcdef\x1b[1;2H\x1b[K").lines(), ["a"]);
        assert_eq!(screen(6, 3, "abc\x1b[1;2H\x1bM\x1b[1;1Hz").lines(), ["z", "abc"]);
    }

    #[test]
    fn leaves_the_other_screen_as_it_was() {
        let mut screen = screen(10, 3, "$ vim\r\n\x1b[?1049h\x1b[2J\x1b[Hfile");
        assert_eq!(screen.lines(), ["file"]);
        assert_eq!(screen.output(), "$ vim");
        screen.feed(b"\x1b[?1049l$ ");
        assert_eq!(screen.lines(), ["$ vim", "$"]);
        assert_eq!(screen.cursor(), (1, 2));
    }

    #[test]
    fn draws_wide_characters_and_accents() {
        let mut screen = screen(6, 2, "日本e\u{301}");
        assert_eq!(screen.lines(), ["日本e\u{301}"]);
        assert_eq!(screen.cursor(), (0, 5));
        screen.feed(b"\x1b[1;2Hx");
        assert_eq!(screen.lines(), [" x本e\u{301}"]);
    }

    #[test]
    fn knows_styles() {
        let screen = screen(10, 1, "\x1b[1;31ma\x1b[22;38;5;200mb\x1b[48;2;1;2;3mc\x1b[0;4:3md\x1b[4:0;97me\x1b[38:2::9:8:7mf");
        let style = |column: usize| screen.rows()[0].cells[column].style;
        assert_eq!(style(0), Style { bold: true, color: Color::Palette(1), ..Style::default() });
        assert_eq!(style(1), Style { color: Color::Palette(200), ..Style::default() });
        assert_eq!(style(2).background, Color::Rgb(1, 2, 3));
        assert_eq!(style(3), Style { underline: true, ..Style::default() });
        assert_eq!(style(4), Style { color: Color::Palette(15), ..Style::default() });
        assert_eq!(style(5).color, Color::Rgb(9, 8, 7));
    }

    #[test]
    fn answers_questions() {
        let screen = screen(10, 4, "ab\x1b[6n\x1b[c\x1b]11;?\x07\x1b[?2026$p");
        let answers = String::from_utf8(screen.replies).unwrap();
        assert_eq!(answers, "\x1b[1;3R\x1b[?62;22c\x1b]11;rgb:0000/0000/0000\x1b\\\x1b[?2026;2$y");
    }

    #[test]
    fn draws_boxes_and_tabs() {
        assert_eq!(screen(12, 2, "\x1b(0lqk\x1b(B\tx").lines(), ["┌─┐     x"]);
    }

    #[test]
    fn changes_its_size() {
        let mut screen = screen(4, 3, "a\r\nb\r\nc");
        screen.resize(6, 2);
        assert_eq!(screen.lines(), ["b", "c"]);
        assert_eq!(screen.output(), "a\nb\nc");
        screen.feed(b"1234567");
        assert_eq!(screen.lines(), ["c12345", "67"]);
    }
}
