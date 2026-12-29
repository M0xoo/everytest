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

/// Resolves a key name such as `Enter`, `a` or `KeyA`. While Shift is held, a key named by its place types another
/// character; one named by its character does not.
pub fn lookup(name: &str, shift: bool) -> Option<Key> {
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
        "ControlOrMeta" if cfg!(target_os = "macos") => return lookup("Meta", shift),
        "ControlOrMeta" => return lookup("Control", shift),
        _ => return function_key(name).or_else(|| character_key(name, shift)),
    };
    Some(named)
}

fn function_key(name: &str) -> Option<Key> {
    let number: u32 = name.strip_prefix('F')?.parse().ok()?;
    (1..=24).contains(&number).then(|| key(name, name, 111 + number, None))
}

/// The keys of an American keyboard that type a character: code, number, and what they type without and with Shift.
/// What macOS itself makes of a shortcut before an app sees it. Browsers elsewhere know theirs.
pub fn mac_commands(modifiers: u8, code: &str) -> &'static [&'static str] {
    let extends = modifiers & SHIFT != 0;
    let known = MAC_COMMANDS.iter().find(|(held, name, ..)| *held == modifiers & !SHIFT && *name == code);
    known.map_or(&[], |(_, _, plain, shifted)| if extends { shifted } else { plain })
}

/// Whether the key puts the caret elsewhere in a text or selects some of it, without changing it.
pub fn moves_caret(modifiers: u8, code: &str) -> bool {
    if code.starts_with("Arrow") || matches!(code, "Home" | "End" | "PageUp" | "PageDown") {
        return true;
    }
    if cfg!(target_os = "macos") {
        mac_commands(modifiers, code).iter().any(|command| command.starts_with("move") || *command == "selectAll")
    } else {
        modifiers & CONTROL != 0 && code == "KeyA"
    }
}

type Commands = &'static [&'static str];

/// The modifiers besides shift, the key, and what it does without and with shift.
const MAC_COMMANDS: &[(u8, &str, Commands, Commands)] = &[
    (0, "Home", &["scrollToBeginningOfDocument"], &["moveToBeginningOfDocumentAndModifySelection"]),
    (0, "End", &["scrollToEndOfDocument"], &["moveToEndOfDocumentAndModifySelection"]),
    (0, "PageUp", &["scrollPageUp"], &["pageUpAndModifySelection"]),
    (0, "PageDown", &["scrollPageDown"], &["pageDownAndModifySelection"]),
    (META, "KeyA", &["selectAll"], &[]),
    (META, "KeyC", &["copy"], &[]),
    (META, "KeyV", &["paste"], &[]),
    (META, "KeyX", &["cut"], &[]),
    (META, "KeyZ", &["undo"], &["redo"]),
    (META, "Backspace", &["deleteToBeginningOfLine"], &["deleteToBeginningOfLine"]),
    (META, "ArrowLeft", &["moveToLeftEndOfLine"], &["moveToLeftEndOfLineAndModifySelection"]),
    (META, "ArrowRight", &["moveToRightEndOfLine"], &["moveToRightEndOfLineAndModifySelection"]),
    (META, "ArrowUp", &["moveToBeginningOfDocument"], &["moveToBeginningOfDocumentAndModifySelection"]),
    (META, "ArrowDown", &["moveToEndOfDocument"], &["moveToEndOfDocumentAndModifySelection"]),
    (ALT, "Backspace", &["deleteWordBackward"], &["deleteWordBackward"]),
    (ALT, "Delete", &["deleteWordForward"], &["deleteWordForward"]),
    (ALT, "ArrowLeft", &["moveWordLeft"], &["moveWordLeftAndModifySelection"]),
    (ALT, "ArrowRight", &["moveWordRight"], &["moveWordRightAndModifySelection"]),
    (ALT, "ArrowUp", &["moveBackward", "moveToBeginningOfParagraph"], &["moveParagraphBackwardAndModifySelection"]),
    (ALT, "ArrowDown", &["moveForward", "moveToEndOfParagraph"], &["moveParagraphForwardAndModifySelection"]),
    (ALT, "PageUp", &["pageUp"], &["pageUp"]),
    (ALT, "PageDown", &["pageDown"], &["pageDown"]),
    (CONTROL, "KeyA", &["moveToBeginningOfParagraph"], &["moveToBeginningOfParagraphAndModifySelection"]),
    (CONTROL, "KeyB", &["moveBackward"], &["moveBackwardAndModifySelection"]),
    (CONTROL, "KeyD", &["deleteForward"], &["deleteForward"]),
    (CONTROL, "KeyE", &["moveToEndOfParagraph"], &["moveToEndOfParagraphAndModifySelection"]),
    (CONTROL, "KeyF", &["moveForward"], &["moveForwardAndModifySelection"]),
    (CONTROL, "KeyH", &["deleteBackward"], &["deleteBackward"]),
    (CONTROL, "KeyK", &["deleteToEndOfParagraph"], &["deleteToEndOfParagraph"]),
    (CONTROL, "KeyN", &["moveDown"], &["moveDownAndModifySelection"]),
    (CONTROL, "KeyP", &["moveUp"], &["moveUpAndModifySelection"]),
    (CONTROL, "KeyT", &["transpose"], &["transpose"]),
    (CONTROL, "KeyV", &["pageDown"], &["pageDownAndModifySelection"]),
    (CONTROL, "KeyY", &["yank"], &["yank"]),
    (CONTROL, "Backspace", &["deleteBackwardByDecomposingPreviousCharacter"], &["deleteBackwardByDecomposingPreviousCharacter"]),
    (CONTROL, "ArrowLeft", &["moveToLeftEndOfLine"], &["moveToLeftEndOfLineAndModifySelection"]),
    (CONTROL, "ArrowRight", &["moveToRightEndOfLine"], &["moveToRightEndOfLineAndModifySelection"]),
    (CONTROL, "ArrowUp", &["scrollPageUp"], &[]),
    (CONTROL, "ArrowDown", &["scrollPageDown"], &[]),
];

const CHARACTERS: &[(&str, u32, char, char)] = &[
    ("Digit1", 49, '1', '!'),
    ("Digit2", 50, '2', '@'),
    ("Digit3", 51, '3', '#'),
    ("Digit4", 52, '4', '$'),
    ("Digit5", 53, '5', '%'),
    ("Digit6", 54, '6', '^'),
    ("Digit7", 55, '7', '&'),
    ("Digit8", 56, '8', '*'),
    ("Digit9", 57, '9', '('),
    ("Digit0", 48, '0', ')'),
    ("Minus", 189, '-', '_'),
    ("Equal", 187, '=', '+'),
    ("BracketLeft", 219, '[', '{'),
    ("BracketRight", 221, ']', '}'),
    ("Backslash", 220, '\\', '|'),
    ("Semicolon", 186, ';', ':'),
    ("Quote", 222, '\'', '"'),
    ("Backquote", 192, '`', '~'),
    ("Comma", 188, ',', '<'),
    ("Period", 190, '.', '>'),
    ("Slash", 191, '/', '?'),
];

fn character_key(name: &str, shift: bool) -> Option<Key> {
    let typed = |character: char, code: &str, virtual_key| {
        let text = character.to_string();
        Some(key(&text, code, virtual_key, Some(&text)))
    };
    let mut characters = name.chars();
    let only = characters.next().filter(|_| characters.next().is_none());
    let placed = name.strip_prefix("Key").filter(|letter| letter.len() == 1).and_then(|letter| letter.chars().next());
    let placed = placed.map(|letter| if shift { letter } else { letter.to_ascii_lowercase() });
    if let Some(letter) = placed.or(only).filter(char::is_ascii_alphabetic) {
        let upper = letter.to_ascii_uppercase();
        return typed(letter, &format!("Key{upper}"), u32::from(upper));
    }
    let on_keyboard =
        CHARACTERS.iter().find(|(code, _, plain, shifted)| *code == name || Some(*plain) == only || Some(*shifted) == only);
    match (on_keyboard, only) {
        (Some(&(code, virtual_key, plain, shifted)), _) => {
            typed(only.unwrap_or(if shift { shifted } else { plain }), code, virtual_key)
        }
        (None, Some(other)) => typed(other, "", 0),
        (None, None) => None,
    }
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
    fn knows_the_keys_that_move_the_caret() {
        let select_all = if cfg!(target_os = "macos") { META } else { CONTROL };
        for (modifiers, code) in [(0, "ArrowUp"), (SHIFT, "ArrowLeft"), (0, "Home"), (CONTROL, "End"), (select_all, "KeyA")] {
            assert!(moves_caret(modifiers, code), "{modifiers} {code}");
        }
        for (modifiers, code) in
            [(0, "Enter"), (0, "Tab"), (0, "Backspace"), (0, "KeyA"), (select_all, "KeyB"), (select_all, "KeyZ")]
        {
            assert!(!moves_caret(modifiers, code), "{modifiers} {code}");
        }
    }

    #[test]
    fn resolves_keys() {
        assert_eq!(lookup("Enter", false).unwrap().text.as_deref(), Some("\r"));
        assert_eq!(lookup("a", false).unwrap().code, "KeyA");
        assert_eq!(lookup("KeyA", false).unwrap().key, "a");
        assert_eq!(lookup("F12", false).unwrap().virtual_key, 123);
        assert_eq!(lookup("F", false).unwrap().code, "KeyF");
        assert_eq!(lookup("é", false).unwrap().text.as_deref(), Some("é"));
        assert_eq!(lookup("a", true).unwrap().key, "a");
        assert_eq!(lookup("KeyA", true).unwrap().text.as_deref(), Some("A"));
        assert_eq!(lookup("Slash", true).unwrap().key, "?");
        assert_eq!(lookup("!", false).unwrap().code, "Digit1");
        assert!(lookup("Entr", false).is_none());
    }
}
