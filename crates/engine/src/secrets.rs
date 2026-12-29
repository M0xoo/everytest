//! Passwords that must not get into a report or a trace.

use std::borrow::Cow;

/// `text` with `***` for the password in every address, as in `postgres://ada:***@localhost/shop`.
pub fn without_passwords(text: &str) -> Cow<'_, str> {
    let mut shown = String::new();
    let mut rest = text;
    while let Some(at) = rest.find("://") {
        let (before, after) = rest.split_at(at + 3);
        let end = after.find(|c: char| c.is_whitespace() || "/?#\"'`".contains(c)).unwrap_or(after.len());
        let password = after[..end].rfind('@').and_then(|end| Some(after[..end].find(':')? + 1..end));
        shown.push_str(before);
        rest = after;
        if let Some(password) = password.filter(|password| !password.is_empty()) {
            shown.push_str(&after[..password.start]);
            shown.push_str("***");
            rest = &after[password.end..];
        }
    }
    if shown.is_empty() {
        return text.into();
    }
    (shown + rest).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_passwords_in_addresses_are_hidden() {
        let shown = |text| without_passwords(text).into_owned();
        assert_eq!(
            shown("run('app', { URL: 'postgres://ada:s@cret@db:5432/shop' })"),
            "run('app', { URL: 'postgres://ada:***@db:5432/shop' })"
        );
        assert_eq!(shown("redis://:secret@one, amqp://ada:secret@two"), "redis://:***@one, amqp://ada:***@two");
        for text in ["goto('http://localhost:3000/@ada')", "https://ada@example.com", "a: b@c", "x://"] {
            assert_eq!(shown(text), text);
        }
    }
}
