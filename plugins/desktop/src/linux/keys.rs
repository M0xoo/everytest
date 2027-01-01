//! Keys by the names that tests use, as X11 and Wayland both number them.

use everytest_plugin_sdk::{PluginError, Result};

pub const SHIFT: u32 = 0xFFE1;
const CONTROL: u32 = 0xFFE3;
const ALT: u32 = 0xFFE9;
const SUPER: u32 = 0xFFEB;

const NAMED: &[(&str, u32)] = &[
    ("Enter", 0xFF0D),
    ("Tab", 0xFF09),
    ("Space", 0x20),
    ("Backspace", 0xFF08),
    ("Escape", 0xFF1B),
    ("Delete", 0xFFFF),
    ("Insert", 0xFF63),
    ("Home", 0xFF50),
    ("End", 0xFF57),
    ("PageUp", 0xFF55),
    ("PageDown", 0xFF56),
    ("ArrowLeft", 0xFF51),
    ("ArrowUp", 0xFF52),
    ("ArrowRight", 0xFF53),
    ("ArrowDown", 0xFF54),
    ("ContextMenu", 0xFF67),
    ("F1", 0xFFBE),
    ("F2", 0xFFBF),
    ("F3", 0xFFC0),
    ("F4", 0xFFC1),
    ("F5", 0xFFC2),
    ("F6", 0xFFC3),
    ("F7", 0xFFC4),
    ("F8", 0xFFC5),
    ("F9", 0xFFC6),
    ("F10", 0xFFC7),
    ("F11", 0xFFC8),
    ("F12", 0xFFC9),
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Key {
    pub symbol: u32,
    /// The keys that are held meanwhile.
    pub held: Vec<u32>,
}

impl Key {
    /// Like `Enter`, `a` or `Control+Shift+n`.
    pub fn parse(name: &str) -> Result<Self> {
        // The last one can be a plus itself.
        let at = name.char_indices().rev().skip(1).find(|(_, letter)| *letter == '+').map(|(at, _)| at);
        let (modifiers, key) = at.map_or(("", name), |at| (&name[..at], &name[at + 1..]));
        let mut held = Vec::new();
        for modifier in modifiers.split('+').filter(|modifier| !modifier.is_empty()) {
            held.push(match modifier {
                "Shift" => SHIFT,
                "Control" | "ControlOrMeta" => CONTROL,
                "Alt" => ALT,
                "Meta" => SUPER,
                _ => return Err(PluginError::invalid(format!("unknown modifier \"{modifier}\""))),
            });
        }
        if let Some((_, symbol)) = NAMED.iter().find(|(known, _)| *known == key) {
            return Ok(Self { symbol: *symbol, held });
        }
        let mut letters = key.chars();
        match (letters.next(), letters.next()) {
            (Some(letter), None) => Ok(Self { symbol: symbol_of(letter), held }),
            _ => Err(PluginError::invalid(format!("unknown key \"{key}\""))),
        }
    }

    pub fn typed(letter: char) -> Self {
        Self { symbol: symbol_of(letter), held: Vec::new() }
    }

    /// What closes a window, which is not up to the app.
    pub fn closes(&self) -> bool {
        self.symbol == 0xFFC1 && self.held == [ALT]
    }
}

fn symbol_of(letter: char) -> u32 {
    match letter {
        '\n' => 0xFF0D,
        '\t' => 0xFF09,
        ' '..='~' | '\u{A0}'..='\u{FF}' => letter.into(),
        _ => 0x0100_0000 | u32::from(letter),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_names_letters_and_modifiers() {
        let key = |symbol, held: &[u32]| Key { symbol, held: held.to_vec() };
        assert_eq!(Key::parse("Enter").unwrap(), key(0xFF0D, &[]));
        assert_eq!(Key::parse("Control+Shift+ArrowLeft").unwrap(), key(0xFF51, &[CONTROL, SHIFT]));
        assert_eq!(Key::parse("ControlOrMeta+a").unwrap(), key(0x61, &[CONTROL]));
        assert_eq!(Key::parse("Control++").unwrap(), key(0x2B, &[CONTROL]));
        assert_eq!(Key::parse("ö").unwrap(), key(0xF6, &[]));
        assert_eq!(Key::parse("📌").unwrap(), key(0x0101_F4CC, &[]));
        assert!(Key::parse("Alt+F4").unwrap().closes());
        assert!(Key::parse("Hyper+a").is_err());
        assert!(Key::parse("Entr").is_err());
    }
}
