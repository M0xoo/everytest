//! The names of keys, as in browsers.

use everytest_plugin_sdk::{PluginError, Result};

const KEYS: &[(&str, &str)] = &[
    ("Enter", "\r"),
    ("Tab", "\t"),
    ("Space", " "),
    ("Backspace", "\u{8}"),
    ("Delete", "\u{7f}"),
    ("Escape", "\u{1b}"),
    ("ArrowUp", "\u{f700}"),
    ("ArrowDown", "\u{f701}"),
    ("ArrowLeft", "\u{f702}"),
    ("ArrowRight", "\u{f703}"),
    ("Home", "\u{f729}"),
    ("End", "\u{f72b}"),
    ("PageUp", "\u{f72c}"),
    ("PageDown", "\u{f72d}"),
];

const MODIFIERS: &[(&str, u32)] =
    &[("Shift", 1 << 1), ("Control", 1 << 2), ("Alt", 1 << 3), ("Meta", 1 << 4), ("ControlOrMeta", 1 << 4)];

/// The key and the modifiers of something like `Meta+a`.
pub fn parse(name: &str) -> Result<(String, u32)> {
    let (modifiers, key) = name.rsplit_once('+').filter(|(modifiers, _)| !modifiers.is_empty()).unwrap_or(("", name));
    let mut held = 0;
    for modifier in modifiers.split('+').filter(|modifier| !modifier.is_empty()) {
        let known = MODIFIERS.iter().find(|(name, _)| *name == modifier);
        held |= known.ok_or_else(|| PluginError::invalid(format!("unknown modifier \"{modifier}\"")))?.1;
    }
    if key == "Back" {
        return Err(PluginError::invalid("an iPhone has no key to go back; tap the app's own button"));
    }
    let named = KEYS.iter().find(|(name, _)| *name == key).map(|(_, code)| (*code).to_owned());
    let single = || (key.chars().count() == 1).then(|| key.to_owned());
    let names = || KEYS.iter().map(|(name, _)| *name).collect::<Vec<_>>().join(", ");
    let code = named.or_else(single);
    Ok((code.ok_or_else(|| PluginError::invalid(format!("unknown key \"{key}\"; there are characters, {}", names())))?, held))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_keys_with_modifiers() {
        assert_eq!(parse("Enter").unwrap(), ("\r".into(), 0));
        assert_eq!(parse("Meta+Shift+a").unwrap(), ("a".into(), 18));
        assert_eq!(parse("+").unwrap(), ("+".into(), 0));
        assert!(parse("Back").is_err());
    }
}
