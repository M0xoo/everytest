//! What a terminal sends for keys and for the mouse.

use everytest_plugin_sdk::{PluginError, Result};

use crate::screen::{Modes, Mouse};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Modifiers {
    shift: bool,
    alt: bool,
    control: bool,
}

impl Modifiers {
    fn any(self) -> bool {
        self != Self::default()
    }

    /// The number xterm has for a combination.
    fn code(self) -> u8 {
        1 + u8::from(self.shift) + 2 * u8::from(self.alt) + 4 * u8::from(self.control)
    }
}

/// The bytes of a key such as `a`, `Enter` or `Control+Shift+ArrowUp`.
pub fn press(key: &str, modes: &Modes) -> Result<Vec<u8>> {
    let mut modifiers = Modifiers::default();
    let mut name = key;
    while let Some((before, after)) = name.split_once('+').filter(|(before, after)| !before.is_empty() && !after.is_empty()) {
        match before {
            "Shift" => modifiers.shift = true,
            "Alt" | "Option" => modifiers.alt = true,
            "Control" | "Ctrl" | "ControlOrMeta" => modifiers.control = true,
            _ => return Err(PluginError::invalid(format!("unknown modifier \"{before}\" in \"{key}\""))),
        }
        name = after;
    }
    let mut characters = name.chars();
    if let (Some(character), None) = (characters.next(), characters.next()) {
        return character_key(character, modifiers).ok_or_else(|| PluginError::invalid(format!("a terminal has no \"{key}\"")));
    }
    named_key(name, modifiers, modes).ok_or_else(|| PluginError::invalid(format!("unknown key \"{key}\"")))
}

fn character_key(character: char, modifiers: Modifiers) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    if modifiers.alt {
        bytes.push(0x1b);
    }
    if modifiers.control {
        bytes.push(match character.to_ascii_uppercase() {
            letter @ '@'..='_' => letter as u8 & 0x1f,
            ' ' | '2' => 0,
            '/' => 0x1f,
            '?' => 0x7f,
            _ => return None,
        });
        return Some(bytes);
    }
    let character = if modifiers.shift { character.to_ascii_uppercase() } else { character };
    bytes.extend(character.encode_utf8(&mut [0; 4]).as_bytes());
    Some(bytes)
}

fn named_key(name: &str, modifiers: Modifiers, modes: &Modes) -> Option<Vec<u8>> {
    let simple = |bytes: &[u8]| {
        let escape: &[u8] = if modifiers.alt { b"\x1b" } else { b"" };
        Some([escape, bytes].concat())
    };
    // Cursor keys end in a letter, the others in a number and a tilde.
    let letter = |letter: char, is_cursor: bool| {
        let sequence = if modifiers.any() {
            format!("\x1b[1;{}{letter}", modifiers.code())
        } else if is_cursor && !modes.application_cursor {
            format!("\x1b[{letter}")
        } else {
            format!("\x1bO{letter}")
        };
        Some(sequence.into_bytes())
    };
    let number = |number: u8| {
        let modifiers = if modifiers.any() { format!(";{}", modifiers.code()) } else { String::new() };
        Some(format!("\x1b[{number}{modifiers}~").into_bytes())
    };
    match name {
        "Enter" | "Return" => simple(b"\r"),
        "Tab" if modifiers.shift => Some(b"\x1b[Z".to_vec()),
        "Tab" => simple(b"\t"),
        "Escape" => simple(b"\x1b"),
        "Space" if modifiers.control => simple(b"\0"),
        "Space" => simple(b" "),
        "Backspace" if modifiers.control => simple(b"\x08"),
        "Backspace" => simple(b"\x7f"),
        "ArrowUp" => letter('A', true),
        "ArrowDown" => letter('B', true),
        "ArrowRight" => letter('C', true),
        "ArrowLeft" => letter('D', true),
        "Home" => letter('H', true),
        "End" => letter('F', true),
        "Insert" => number(2),
        "Delete" => number(3),
        "PageUp" => number(5),
        "PageDown" => number(6),
        "F1" => letter('P', false),
        "F2" => letter('Q', false),
        "F3" => letter('R', false),
        "F4" => letter('S', false),
        "F5" => number(15),
        "F6" => number(17),
        "F7" => number(18),
        "F8" => number(19),
        "F9" => number(20),
        "F10" => number(21),
        "F11" => number(23),
        "F12" => number(24),
        _ => None,
    }
}

/// Text as it arrives when somebody types it.
pub fn typed(text: &str) -> Vec<u8> {
    text.replace("\r\n", "\r").replace('\n', "\r").into_bytes()
}

pub fn pasted(text: &str, modes: &Modes) -> Vec<u8> {
    let text = typed(text);
    if modes.bracketed_paste { [b"\x1b[200~", &text[..], b"\x1b[201~"].concat() } else { text }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseEvent {
    /// The left button is 0, the middle one 1 and the right one 2.
    Down(u8),
    Up(u8),
    Move,
    WheelUp,
    WheelDown,
}

/// Fails when the program would not notice.
pub fn mouse(event: MouseEvent, (row, column): (usize, usize), modes: &Modes) -> Result<Vec<u8>> {
    let needed = if event == MouseEvent::Move { Mouse::Moves } else { Mouse::Clicks };
    if modes.mouse < needed {
        let what = if event == MouseEvent::Move { "moves of the mouse" } else { "the mouse" };
        return Err(PluginError::invalid(format!("the program does not listen to {what}")));
    }
    let button = match event {
        MouseEvent::Down(button) | MouseEvent::Up(button) => button,
        MouseEvent::Move => 35,
        MouseEvent::WheelUp => 64,
        MouseEvent::WheelDown => 65,
    };
    let is_up = matches!(event, MouseEvent::Up(_));
    if modes.sgr_mouse {
        let last = if is_up { 'm' } else { 'M' };
        return Ok(format!("\x1b[<{button};{};{}{last}", column + 1, row + 1).into_bytes());
    }
    let place =
        |at: usize| u8::try_from(at + 33).map_err(|_| PluginError::invalid("the program cannot tell clicks this far out"));
    Ok(vec![0x1b, b'[', b'M', if is_up { 3 } else { button } + 32, place(column)?, place(row)?])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screen::Screen;

    #[test]
    fn sends_what_xterm_sends() {
        let mut screen = Screen::new(10, 2);
        let pressed = |key: &str, screen: &Screen| String::from_utf8(press(key, &screen.modes).unwrap()).unwrap();
        assert_eq!(pressed("ArrowUp", &screen), "\x1b[A");
        for (key, bytes) in [
            ("a", "a"),
            ("+", "+"),
            ("Control+c", "\x03"),
            ("Alt+x", "\x1bx"),
            ("Shift+a", "A"),
            ("Shift+Tab", "\x1b[Z"),
            ("Control+ArrowRight", "\x1b[1;5C"),
            ("F1", "\x1bOP"),
            ("Shift+F5", "\x1b[15;2~"),
            ("Delete", "\x1b[3~"),
        ] {
            assert_eq!(pressed(key, &screen), bytes, "{key}");
        }
        assert!(press("Meta+a", &screen.modes).is_err());
        assert!(press("Entre", &screen.modes).is_err());
        assert!(mouse(MouseEvent::Down(0), (0, 0), &screen.modes).is_err());
        screen.feed(b"\x1b[?1h\x1b[?1000;1006h");
        assert_eq!(pressed("ArrowUp", &screen), "\x1bOA");
        assert_eq!(mouse(MouseEvent::Up(0), (1, 4), &screen.modes).unwrap(), b"\x1b[<0;5;2m");
    }
}
