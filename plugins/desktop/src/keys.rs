//! The keys of a Mac.

use std::{collections::HashMap, sync::OnceLock};

use everytest_plugin_sdk::{PluginError, Result};

use crate::ax::{self, COMMAND, CONTROL, OPTION, SHIFT};

/// Where the letters are on the keyboard of whoever sits there, as shortcuts go by that. Filled by [`learn`].
static LETTERS: OnceLock<HashMap<char, u16>> = OnceLock::new();

/// Has to run on the first thread, where the system answers questions about keyboards.
pub fn learn() {
    let _ = LETTERS.set(ax::letters());
}

const NAMED: &[(&str, u16)] = &[
    ("Enter", 36),
    ("Tab", 48),
    ("Space", 49),
    ("Backspace", 51),
    ("Escape", 53),
    ("Delete", 117),
    ("Home", 115),
    ("End", 119),
    ("PageUp", 116),
    ("PageDown", 121),
    ("ArrowLeft", 123),
    ("ArrowRight", 124),
    ("ArrowDown", 125),
    ("ArrowUp", 126),
    ("F1", 122),
    ("F2", 120),
    ("F3", 99),
    ("F4", 118),
    ("F5", 96),
    ("F6", 97),
    ("F7", 98),
    ("F8", 100),
    ("F9", 101),
    ("F10", 109),
    ("F11", 103),
    ("F12", 111),
];

pub struct Key {
    pub code: u16,
    pub flags: u64,
    /// What it writes; nothing where the key itself says that.
    pub text: String,
}

impl Key {
    /// Like `Enter`, `a` or `Meta+Shift+n`.
    pub fn parse(name: &str) -> Result<Self> {
        // The last one can be a plus itself.
        let at = name.char_indices().rev().skip(1).find(|(_, letter)| *letter == '+').map(|(at, _)| at);
        let (held, key) = at.map_or(("", name), |at| (&name[..at], &name[at + 1..]));
        let mut flags = 0;
        for modifier in held.split('+').filter(|modifier| !modifier.is_empty()) {
            flags |= match modifier {
                "Shift" => SHIFT,
                "Control" => CONTROL,
                "Alt" => OPTION,
                "Meta" | "ControlOrMeta" => COMMAND,
                _ => return Err(PluginError::invalid(format!("unknown modifier \"{modifier}\""))),
            };
        }
        if let Some((_, code)) = NAMED.iter().find(|(known, _)| *known == key) {
            return Ok(Self { code: *code, flags, text: String::new() });
        }
        let mut letters = key.chars();
        match (letters.next(), letters.next()) {
            // An app would not know a shortcut that also says what it writes.
            (Some(letter), None) if flags & (COMMAND | CONTROL) != 0 => {
                let code = Self::typed(letter).code;
                Ok(Self { code, flags, text: String::new() })
            }
            (Some(letter), None) => Ok(Self { flags, ..Self::typed(letter) }),
            _ => Err(PluginError::invalid(format!("unknown key \"{key}\""))),
        }
    }

    pub fn typed(letter: char) -> Self {
        let named = |code| Self { code, flags: 0, text: String::new() };
        match letter {
            '\n' => named(36),
            '\t' => named(48),
            _ => {
                let plain = letter.to_ascii_lowercase();
                let code = LETTERS.get_or_init(ax::letters).get(&plain).copied().unwrap_or_default();
                Self { code, flags: 0, text: letter.into() }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_names_of_keys() {
        let known = |name| Key::parse(name).map(|key| (key.code, key.flags, key.text)).unwrap();
        assert_eq!(known("Enter"), (36, 0, String::new()));
        assert_eq!(known("Meta+Shift+n"), (known("n").0, COMMAND | SHIFT, String::new()));
        assert_eq!(known("+").2, "+");
        assert_eq!(known("Meta++"), (known("+").0, COMMAND, String::new()));
        assert!(Key::parse("Hyper+a").is_err());
        assert!(Key::parse("Entr").is_err());
    }
}
