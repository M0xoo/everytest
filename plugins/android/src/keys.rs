//! The numbers Android has for keys.

use everytest_plugin_sdk::{PluginError, Result};

const KEYS: &[(&str, i32)] = &[
    ("Home", 3),
    ("Back", 4),
    ("ArrowUp", 19),
    ("ArrowDown", 20),
    ("ArrowLeft", 21),
    ("ArrowRight", 22),
    ("VolumeUp", 24),
    ("VolumeDown", 25),
    ("Power", 26),
    ("Tab", 61),
    ("Space", 62),
    ("Enter", 66),
    ("Backspace", 67),
    ("Menu", 82),
    ("Search", 84),
    ("PageUp", 92),
    ("PageDown", 93),
    ("Escape", 111),
    ("Delete", 112),
    ("MoveHome", 122),
    ("End", 123),
    ("AppSwitch", 187),
];

const MODIFIERS: &[(&str, i32)] = &[("Shift", 0x41), ("Alt", 0x12), ("Control", 0x3000), ("Meta", 0x3_0000)];

/// The key and the modifiers of something like `Control+a`, or `#82` for a key without a name.
pub fn parse(name: &str) -> Result<(i32, i32)> {
    let (modifiers, key) = name.rsplit_once('+').map_or(("", name), |(modifiers, key)| (modifiers, key));
    let mut meta = 0;
    for modifier in modifiers.split('+').filter(|modifier| !modifier.is_empty()) {
        let known = MODIFIERS.iter().find(|(name, _)| *name == modifier);
        meta |= known.ok_or_else(|| PluginError::invalid(format!("unknown modifier \"{modifier}\"")))?.1;
    }
    let code = match key.as_bytes() {
        [letter] if letter.is_ascii_alphabetic() => Some(29 + i32::from(letter.to_ascii_lowercase() - b'a')),
        [digit] if digit.is_ascii_digit() => Some(7 + i32::from(digit - b'0')),
        [b'#', ..] => key[1..].parse().ok(),
        _ => KEYS.iter().find(|(name, _)| *name == key).map(|(_, code)| *code),
    };
    let names = || KEYS.iter().map(|(name, _)| *name).collect::<Vec<_>>().join(", ");
    Ok((
        code.ok_or_else(|| PluginError::invalid(format!("unknown key \"{key}\"; there are letters, digits, {}", names())))?,
        meta,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_keys_with_modifiers() {
        assert_eq!(parse("Enter").unwrap(), (66, 0));
        assert_eq!(parse("Control+a").unwrap(), (29, 0x3000));
        assert_eq!(parse("7").unwrap(), (14, 0));
        assert!(parse("Nowhere").is_err());
    }
}
