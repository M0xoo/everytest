//! Keyboard input as Chromium expects it.

use serde::Serialize;

pub const ALT: u8 = 1;
pub const CONTROL: u8 = 2;
pub const META: u8 = 4;
pub const SHIFT: u8 = 8;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Key {
    pub key: String,
    pub code: String,
    #[serde(rename = "windowsVirtualKeyCode")]
    pub virtual_key: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

fn key(key: &str, code: &str, virtual_key: u32, text: Option<&str>) -> Key {
    Key { key: key.into(), code: code.into(), virtual_key, text: text.map(Into::into) }
}

/// Splits `Control+Shift+A` into modifier names and the final key. `+` itself is a valid key.
pub fn split_chord(chord: &str) -> (Vec<&str>, &str) {
    let mut modifiers = Vec::new();
    let mut rest = chord;
    while let Some((modifier, tail)) = rest.split_once('+') {
        if modifier.is_empty() || tail.is_empty() {
            break;
        }
        modifiers.push(modifier);
        rest = tail;
    }
    (modifiers, rest)
}

pub fn modifier_bit(name: &str) -> Option<u8> {
    Some(match name {
        "Alt" => ALT,
        "Control" => CONTROL,
        "Meta" => META,
        "Shift" => SHIFT,
        "ControlOrMeta" if cfg!(target_os = "macos") => META,
        "ControlOrMeta" => CONTROL,
        _ => return None,
    })
}

/// Resolves a key name such as `Enter`, `a` or `KeyA`.
pub fn lookup(name: &str) -> Option<Key> {
    let named = match name {
        "Enter" => key("Enter", "Enter", 13, Some("\r")),
        "Tab" => key("Tab", "Tab", 9, None),
        "Escape" => key("Escape", "Escape", 27, None),
        "Backspace" => key("Backspace", "Backspace", 8, None),
        "Delete" => key("Delete", "Delete", 46, None),
        "Space" | " " => key(" ", "Space", 32, Some(" ")),
        "ArrowLeft" => key("ArrowLeft", "ArrowLeft", 37, None),
        "ArrowUp" => key("ArrowUp", "ArrowUp", 38, None),
        "ArrowRight" => key("ArrowRight", "ArrowRight", 39, None),
        "ArrowDown" => key("ArrowDown", "ArrowDown", 40, None),
        "Home" => key("Home", "Home", 36, None),
        "End" => key("End", "End", 35, None),
        "PageUp" => key("PageUp", "PageUp", 33, None),
        "PageDown" => key("PageDown", "PageDown", 34, None),
        "Insert" => key("Insert", "Insert", 45, None),
        "Alt" => key("Alt", "AltLeft", 18, None),
        "Control" => key("Control", "ControlLeft", 17, None),
        "Meta" => key("Meta", "MetaLeft", 91, None),
        "Shift" => key("Shift", "ShiftLeft", 16, None),
        "ControlOrMeta" if cfg!(target_os = "macos") => return lookup("Meta"),
        "ControlOrMeta" => return lookup("Control"),
        _ => return function_key(name).or_else(|| character_key(name)),
    };
    Some(named)
}

fn function_key(name: &str) -> Option<Key> {
    let number: u32 = name.strip_prefix('F')?.parse().ok()?;
    (1..=24).contains(&number).then(|| key(name, name, 111 + number, None))
}

fn character_key(name: &str) -> Option<Key> {
    if let Some(letter) = name.strip_prefix("Key").filter(|l| l.len() == 1) {
        return character_key(&letter.to_ascii_lowercase());
    }
    if let Some(digit) = name.strip_prefix("Digit").filter(|d| d.len() == 1) {
        return character_key(digit);
    }
    let mut characters = name.chars();
    let character = characters.next()?;
    if characters.next().is_some() {
        return None;
    }
    let upper = character.to_ascii_uppercase();
    let (code, virtual_key) = match character {
        c if c.is_ascii_alphabetic() => (format!("Key{upper}"), u32::from(upper)),
        c if c.is_ascii_digit() => (format!("Digit{c}"), u32::from(c)),
        _ => (String::new(), 0),
    };
    Some(key(name, &code, virtual_key, Some(name)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_chords() {
        assert_eq!(split_chord("Enter"), (vec![], "Enter"));
        assert_eq!(split_chord("Control+Shift+a"), (vec!["Control", "Shift"], "a"));
        assert_eq!(split_chord("+"), (vec![], "+"));
        assert_eq!(split_chord("Control++"), (vec!["Control"], "+"));
    }

    #[test]
    fn resolves_keys() {
        assert_eq!(lookup("Enter").unwrap().text.as_deref(), Some("\r"));
        assert_eq!(lookup("a").unwrap().code, "KeyA");
        assert_eq!(lookup("KeyA").unwrap().key, "a");
        assert_eq!(lookup("F12").unwrap().virtual_key, 123);
        assert_eq!(lookup("F").unwrap().code, "KeyF");
        assert_eq!(lookup("é").unwrap().text.as_deref(), Some("é"));
        assert!(lookup("Entr").is_none());
    }
}
