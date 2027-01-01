//! Keys by the names that tests use.

use everytest_plugin_sdk::{PluginError, Result};
use windows::Win32::UI::Input::KeyboardAndMouse::{VIRTUAL_KEY, VK_CONTROL, VK_MENU, VK_SHIFT, VkKeyScanW};

/// The name, what Windows calls it, and whether it is one of those that keyboards got later.
const NAMED: &[(&str, u16, bool)] = &[
    ("Enter", 0x0D, false),
    ("Tab", 0x09, false),
    ("Space", 0x20, false),
    ("Backspace", 0x08, false),
    ("Escape", 0x1B, false),
    ("Delete", 0x2E, true),
    ("Insert", 0x2D, true),
    ("Home", 0x24, true),
    ("End", 0x23, true),
    ("PageUp", 0x21, true),
    ("PageDown", 0x22, true),
    ("ArrowLeft", 0x25, true),
    ("ArrowUp", 0x26, true),
    ("ArrowRight", 0x27, true),
    ("ArrowDown", 0x28, true),
    ("F1", 0x70, false),
    ("F2", 0x71, false),
    ("F3", 0x72, false),
    ("F4", 0x73, false),
    ("F5", 0x74, false),
    ("F6", 0x75, false),
    ("F7", 0x76, false),
    ("F8", 0x77, false),
    ("F9", 0x78, false),
    ("F10", 0x79, false),
    ("F11", 0x7A, false),
    ("F12", 0x7B, false),
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stroke {
    Key {
        code: u16,
        is_extended: bool,
    },
    /// No key of this keyboard writes it.
    Letter(char),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Key {
    pub stroke: Stroke,
    /// The keys that are held meanwhile.
    pub held: Vec<VIRTUAL_KEY>,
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
                "Shift" => VK_SHIFT,
                "Control" | "ControlOrMeta" => VK_CONTROL,
                "Alt" => VK_MENU,
                "Meta" => {
                    return Err(PluginError::invalid("Windows keeps shortcuts with its own key to itself; apps use Control"));
                }
                _ => return Err(PluginError::invalid(format!("unknown modifier \"{modifier}\""))),
            });
        }
        if let Some((_, code, is_extended)) = NAMED.iter().find(|(known, ..)| *known == key) {
            return Ok(Self { stroke: Stroke::Key { code: *code, is_extended: *is_extended }, held });
        }
        let mut letters = key.chars();
        match (letters.next(), letters.next()) {
            (Some(letter), None) => Ok(Self::writing(letter, held)),
            _ => Err(PluginError::invalid(format!("unknown key \"{key}\""))),
        }
    }

    /// The key that writes a letter, with those that have to be held for that.
    fn writing(letter: char, mut held: Vec<VIRTUAL_KEY>) -> Self {
        let mut units = [0; 2];
        let found = match letter.encode_utf16(&mut units) {
            // SAFETY: only looks at the layout of the keyboard.
            [unit] => unsafe { VkKeyScanW(*unit) },
            _ => -1,
        };
        let [code, needs] = found.to_le_bytes();
        // More than these three are for keyboards of a few languages.
        if found == -1 || needs > 7 {
            return Self { stroke: Stroke::Letter(letter), held };
        }
        for (bit, key) in [(1, VK_SHIFT), (2, VK_CONTROL), (4, VK_MENU)] {
            if needs & bit != 0 && !held.contains(&key) {
                held.push(key);
            }
        }
        Self { stroke: Stroke::Key { code: code.into(), is_extended: false }, held }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_names_of_keys() {
        let key =
            |code, is_extended, held: &[VIRTUAL_KEY]| Key { stroke: Stroke::Key { code, is_extended }, held: held.to_vec() };
        assert_eq!(Key::parse("Enter").unwrap(), key(0x0D, false, &[]));
        assert_eq!(Key::parse("Control+Shift+ArrowLeft").unwrap(), key(0x25, true, &[VK_CONTROL, VK_SHIFT]));
        assert_eq!(Key::parse("ControlOrMeta+a").unwrap(), key(0x41, false, &[VK_CONTROL]));
        assert_eq!(Key::parse("A").unwrap(), key(0x41, false, &[VK_SHIFT]));
        assert_eq!(Key::parse("Control++").unwrap().held[0], VK_CONTROL);
        assert_eq!(Key::parse("📌").unwrap().stroke, Stroke::Letter('📌'));
        assert!(Key::parse("Meta+a").is_err());
        assert!(Key::parse("Hyper+a").is_err());
        assert!(Key::parse("Entr").is_err());
    }
}
