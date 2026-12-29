//! What an app shows its windows on. Each has one of its own, so nobody sees them, and they can have a mouse and a keyboard.

use std::sync::Arc;

use everytest_app_sdk::{Area, Point};
use everytest_plugin_sdk::Result;

use super::{keys::Key, wayland::Wayland, x11::X11};

pub const SIZE: (u16, u16) = (1280, 1024);

pub struct Window {
    pub id: u64,
    pub title: String,
    /// Where the app draws.
    pub area: Area,
    /// A menu, a list that opened or the like.
    pub is_popup: bool,
    /// Whether it keeps the others from being used, as far as the display knows.
    pub is_modal: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Button {
    Left,
    Right,
}

#[derive(Clone)]
pub enum Display {
    X11(Arc<X11>),
    Wayland(Arc<Wayland>),
}

macro_rules! on_either {
    ($display:expr, $on:ident => $call:expr) => {
        match $display {
            Display::X11($on) => $call,
            Display::Wayland($on) => $call,
        }
    };
}

impl Display {
    /// The frontmost first.
    pub fn windows(&self) -> Result<Vec<Window>> {
        match self {
            Self::X11(display) => Ok(display.windows()),
            Self::Wayland(display) => display.windows(),
        }
    }

    pub fn raise(&self, window: u64) -> Result<()> {
        match self {
            Self::X11(display) => display.raise(u32::try_from(window).unwrap_or_default()),
            Self::Wayland(display) => display.raise(window)?,
        }
        Ok(())
    }

    /// Asks a window to close, as its button does.
    pub fn close(&self, window: u64) -> Result<()> {
        match self {
            Self::X11(display) => display.close(u32::try_from(window).unwrap_or_default()),
            Self::Wayland(display) => display.close(window)?,
        }
        Ok(())
    }

    pub fn point_at(&self, point: Point) -> Result<()> {
        on_either!(self, display => display.point_at(point))
    }

    pub fn button(&self, button: Button, is_down: bool) -> Result<()> {
        on_either!(self, display => display.button(button, is_down))
    }

    pub fn click(&self, point: Point, button: Button, times: usize) -> Result<()> {
        on_either!(self, display => display.part_from_last_click(point));
        self.point_at(point)?;
        for _ in 0..times {
            self.button(button, true)?;
            self.button(button, false)?;
        }
        Ok(())
    }

    /// Turns the wheel by so many steps, to the right and down.
    pub fn wheel(&self, across: i32, down: i32) -> Result<()> {
        on_either!(self, display => display.wheel(across, down))
    }

    pub fn press(&self, key: &Key) -> Result<()> {
        on_either!(self, display => display.press(key.symbol, &key.held))
    }

    pub fn clipboard(&self) -> Result<String> {
        on_either!(self, display => display.clipboard())
    }

    pub fn set_clipboard(&self, text: String) -> Result<()> {
        on_either!(self, display => display.set_clipboard(text))
    }

    /// The colors of the screen, four bytes each, blue first.
    pub fn picture(&self) -> Result<Vec<u8>> {
        on_either!(self, display => display.picture())
    }
}
