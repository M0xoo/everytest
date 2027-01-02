//! Keeps passwords and other secrets out of everything that is written.

use std::{
    fs,
    path::{Path, PathBuf},
};

use serde_json::Value;

/// Stands for what is not shown.
pub const HIDDEN: &str = "•••";

/// The secrets of a run. The title of every step and every text that is written goes through [`Mask::clean`].
#[derive(Debug, Clone, Default)]
pub struct Mask {
    /// The longest first, as one may be a part of another.
    entries: Vec<Entry>,
    /// The titles of tests and the files they are from.
    names: Vec<(String, PathBuf)>,
    /// Those that have a secret in them as their files do, the longest first. They stay as they are.
    shown: Vec<String>,
}

#[derive(Debug, Clone)]
struct Entry {
    text: String,
    instead: String,
    /// Whether it is known to be a secret, and not only something typed that may be one.
    is_sure: bool,
    /// All of what is typed, as long as nobody knows where it goes.
    typed: Option<String>,
}

/// Why something typed is hidden that may be no secret.
const NOT_FOUND: &str = " (hidden: the field was not found)";

impl Mask {
    /// Begins another run in `env`. What a kept test has typed stays hidden as long as it is there.
    pub fn begin<'a>(&mut self, has_kept: bool, env: impl IntoIterator<Item = (&'a String, &'a String)>) {
        self.entries.retain(|entry| has_kept && entry.is_sure);
        self.names.clear();
        self.shown.clear();
        self.read_env(env);
    }

    /// Takes the titles of tests. One that stands in its file with a secret in it tells nobody anything new.
    pub fn read_names<'a>(&mut self, names: impl IntoIterator<Item = (&'a str, &'a Path)>) {
        self.names = names.into_iter().map(|(title, file)| (title.to_owned(), file.to_owned())).collect();
        for at in 0..self.entries.len() {
            if self.entries[at].is_sure {
                let secret = self.entries[at].text.clone();
                self.show_names_with(&secret);
            }
        }
    }

    fn show_names_with(&mut self, secret: &str) {
        for (title, file) in &self.names {
            // A title that is nothing else would show the secret wherever it turns up.
            let has_more = title.len() > secret.len() && title.contains(secret);
            if has_more && !self.shown.contains(title) && fs::read_to_string(file).is_ok_and(|text| text.contains(title)) {
                let at = self.shown.partition_point(|shown| shown.len() >= title.len());
                self.shown.insert(at, title.clone());
            }
        }
    }

    /// Takes the secrets that an environment has by name.
    pub fn read_env<'a>(&mut self, env: impl IntoIterator<Item = (&'a String, &'a String)>) {
        /// A shorter one is more likely a number or a switch.
        const SHORTEST: usize = 8;
        for (_, value) in env.into_iter().filter(|(name, value)| names_a_secret(name) && value.chars().count() >= SHORTEST) {
            self.add(value);
        }
    }

    /// Hides a title that has something typed in it, until [`Mask::know`] says that it is no secret. `typed` is all
    /// of that, unless more of it is typed by other steps.
    pub fn hide(&mut self, title: &str, instead: &str, typed: Option<&str>) {
        self.insert(title, instead, false, typed);
    }

    /// Takes in where a text is about to go. What is typed twice at once, maybe into different fields, stays hidden.
    pub fn found(&mut self, typed: &str, is_secret: bool) {
        if is_secret {
            self.add(typed);
        }
        let mut waiting = self.entries.iter().filter(|entry| entry.typed.as_deref() == Some(typed));
        if let (Some(entry), None) = (waiting.next(), waiting.next()) {
            let title = entry.text.clone();
            self.know(&title, is_secret);
        }
    }

    /// Whether that title is hidden.
    pub fn hides(&self, title: &str) -> bool {
        self.entries.iter().any(|entry| entry.text == title)
    }

    /// Whether something was typed that may turn out to be a secret.
    pub fn is_waiting(&self) -> bool {
        self.entries.iter().any(|entry| !entry.is_sure)
    }

    /// Settles what [`Mask::hide`] began.
    pub fn know(&mut self, title: &str, is_secret: bool) {
        let Some(at) = self.entries.iter().position(|entry| !entry.is_sure && entry.text == title) else { return };
        let entry = self.entries.remove(at);
        if is_secret && !self.knows(title) {
            self.insert(title, &entry.instead, true, None);
        }
    }

    /// Hides a secret, such as a text that was typed into a password field, wherever it turns up.
    pub fn add(&mut self, secret: &str) {
        /// Less than that is part of other words.
        const SHORTEST: usize = 4;
        let secret = secret.trim_matches(['\t', '\r', '\n']);
        // The most common password of tests is also what its field is called.
        if secret.chars().count() < SHORTEST || secret.eq_ignore_ascii_case("password") {
            return;
        }
        let quoted = Value::from(secret).to_string();
        let in_page = secret.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
        for text in [secret, &quoted[1..quoted.len() - 1], &in_page] {
            if !self.knows(text) {
                self.insert(text, HIDDEN, true, None);
                self.show_names_with(text);
            }
        }
    }

    fn knows(&self, text: &str) -> bool {
        self.entries.iter().any(|entry| entry.is_sure && entry.text == text)
    }

    fn insert(&mut self, text: &str, instead: &str, is_sure: bool, typed: Option<&str>) {
        let at = self.entries.partition_point(|entry| entry.text.len() >= text.len());
        self.entries.insert(
            at,
            Entry { text: text.to_owned(), instead: instead.to_owned(), is_sure, typed: typed.map(ToOwned::to_owned) },
        );
    }

    /// Hides every secret in `said`, also as an address, JSON or a page spells it, and what an address in it says by the
    /// name of one.
    pub fn clean(&self, said: &mut String) {
        self.clean_known(said);
        hide_in_addresses(said);
    }

    /// Only hides the secrets that are known, for files such as scripts, which have to stay as they are otherwise.
    pub fn clean_known(&self, said: &mut String) {
        if let Some((at, name)) = self.shown.iter().find_map(|name| Some((said.find(name)?, name))) {
            let mut after = said.split_off(at + name.len());
            said.truncate(at);
            self.clean_known(said);
            self.clean_known(&mut after);
            *said += name;
            *said += &after;
            return;
        }
        for Entry { text, instead, is_sure, .. } in &self.entries {
            if *is_sure {
                replace(said, text, instead);
            } else {
                replace(said, text, &format!("{instead}{NOT_FOUND}"));
            }
        }
    }

    /// The same for every text in `said`.
    pub fn clean_json(&self, said: &mut Value) {
        match said {
            Value::String(text) => self.clean(text),
            Value::Array(items) => items.iter_mut().for_each(|item| self.clean_json(item)),
            Value::Object(fields) => {
                // So a trace lists what an address asks for.
                if fields.get("name").and_then(Value::as_str).is_some_and(asks_with_a_secret)
                    && let Some(Value::String(value)) = fields.get_mut("value")
                {
                    HIDDEN.clone_into(value);
                }
                fields.values_mut().for_each(|value| self.clean_json(value));
            }
            _ => {}
        }
    }
}

/// Whether what an environment has by this name is a secret.
pub fn names_a_secret(name: &str) -> bool {
    let last = name.rsplit('_').next().unwrap_or_default();
    let ends_with = |end: &str| {
        let from = name.len().checked_sub(end.len());
        from.is_some_and(|from| name.as_bytes()[from..].eq_ignore_ascii_case(end.as_bytes()))
    };
    ["PASSWORD", "PASSWD", "PASSPHRASE", "SECRET", "TOKEN"].iter().any(|word| last.eq_ignore_ascii_case(word))
        || ["API_KEY", "ACCESS_KEY", "PRIVATE_KEY", "EVERYTEST_KEY"].into_iter().any(ends_with)
}

/// Whether an address says a secret by this name, such as `access_token` or `apiKey`.
fn asks_with_a_secret(name: &str) -> bool {
    let name = name.to_ascii_lowercase().replace('-', "_");
    ["password", "passwd", "passphrase", "secret", "token", "_key", "apikey", "accesskey", "privatekey"]
        .iter()
        .any(|end| name.ends_with(end))
        || name == "key"
}

/// Hides what comes after `?token=` and the like.
fn hide_in_addresses(said: &mut String) {
    let ends = |letter: char| letter.is_whitespace() || letter.is_control() || "&#\"'`\\<>".contains(letter);
    let mut clean = String::new();
    let mut from = 0;
    for (at, _) in said.match_indices('=') {
        if at < from {
            continue;
        }
        let before = &said[..at];
        let name = before
            .rfind(|letter: char| !letter.is_ascii_alphanumeric() && !"_-".contains(letter))
            .map_or(0, |at| at + before[at..].chars().next().map_or(0, char::len_utf8));
        let is_asked = before[..name].ends_with(['?', '&', '#']) || before[..name].ends_with("&amp;");
        let value = &said[at + 1..];
        let value = &value[..value.find(ends).unwrap_or(value.len())];
        // In the code of a test it can be a variable.
        if is_asked && !value.is_empty() && !value.starts_with("${") && asks_with_a_secret(&before[name..]) {
            clean += &said[from..=at];
            clean += HIDDEN;
            from = at + 1 + value.len();
        }
    }
    if from > 0 {
        clean += &said[from..];
        *said = clean;
    }
}

fn replace(said: &mut String, text: &str, instead: &str) {
    /// A shorter one may be a part of another word or number by chance.
    const LONG: usize = 8;
    let is_long = text.len() >= LONG;
    let Some(first) = text.bytes().next() else { return };
    let may_begin = |byte: &u8| *byte == first || *byte == b'%' || *byte == b'+' && first == b' ';
    let mut clean = String::new();
    let (mut at, mut from) = (0, 0);
    while let Some(next) = said.as_bytes()[at..].iter().position(may_begin) {
        at += next;
        let found = encoded(&said.as_bytes()[at..], text);
        if let Some(length) = found.filter(|length| is_long || stands_alone(said.as_bytes(), at, at + length)) {
            clean += &said[from..at];
            clean += instead;
            at += length;
            from = at;
        } else {
            at += 1;
        }
    }
    if from > 0 {
        clean += &said[from..];
        *said = clean;
    }
}

/// How long `text` is at the start of `said`, where any part of it may be percent-encoded. Browsers, forms and scripts each
/// choose others.
fn encoded(said: &[u8], text: &str) -> Option<usize> {
    if said.starts_with(text.as_bytes()) {
        return Some(text.len());
    }
    let mut at = 0;
    for byte in text.bytes() {
        at += match said.get(at)? {
            b'%' if said.get(at + 1..at + 3).and_then(hex) == Some(byte) => 3,
            b'+' if byte == b' ' => 1,
            found if *found == byte => 1,
            _ => return None,
        };
    }
    (at > 0).then_some(at)
}

fn hex(digits: &[u8]) -> Option<u8> {
    u8::from_str_radix(str::from_utf8(digits).ok()?, 16).ok()
}

/// Whether no word, number or path goes on around that part of `said`, and it is no function that is called.
fn stands_alone(said: &[u8], start: usize, end: usize) -> bool {
    let is_joined = |byte: Option<&u8>| byte.is_some_and(|byte| b"/-_".contains(byte));
    let has_ending = said.get(end) == Some(&b'.') && said.get(end + 1).is_some_and(u8::is_ascii_alphanumeric);
    let is_called = said.get(end) == Some(&b'(');
    if is_joined(start.checked_sub(1).and_then(|at| said.get(at))) || is_joined(said.get(end)) || has_ending || is_called {
        return false;
    }
    let goes_on =
        |inside: u8, outside: Option<&u8>| inside.is_ascii_alphanumeric() && outside.is_some_and(u8::is_ascii_alphanumeric);
    let is_after_code = start >= 3 && said[start - 3] == b'%' && hex(&said[start - 2..start]).is_some();
    let before = start.checked_sub(1).and_then(|before| said.get(before)).filter(|_| !is_after_code);
    !goes_on(said[start], before) && !goes_on(said[end - 1], said.get(end))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cleaned(secrets: &[&str], said: &str) -> String {
        let mut mask = Mask::default();
        secrets.iter().for_each(|secret| mask.add(secret));
        let mut said = said.to_owned();
        mask.clean(&mut said);
        said
    }

    #[test]
    fn knows_secrets_by_their_names() {
        let secret = ["TOKEN", "db_password", "Shop_Secret", "OPENAI_API_KEY", "MYACCESS_KEY", "ключ_TOKEN"];
        assert!(secret.into_iter().all(names_a_secret));
        let known = ["", "KEY", "TOKENS", "TOKEN_LIMIT", "MYTOKEN", "ключ", "é_KEY"];
        assert!(!known.into_iter().any(names_a_secret));
    }

    #[test]
    fn hides_a_secret_however_it_is_spelled() {
        for spelled in ["p@ß 1!", "p%40%C3%9F%201!", "p%40%c3%9f+1%21", "p@%C3%9F%201!"] {
            let said = format!("/é?a=1+1&password={spelled}&b=%20ü");
            assert_eq!(cleaned(&["p@ß 1!"], &said), "/é?a=1+1&password=•••&b=%20ü", "{spelled}");
        }
        assert_eq!(cleaned(&["abc%25defg"], "abc%25defg, abc%2525defg"), "•••, •••");
        assert_eq!(cleaned(&["p@ß 1!"], "100%, p%40 and +"), "100%, p%40 and +");
        assert_eq!(cleaned(&["a\"b\\c"], r#"{"password":"a\"b\\c"}"#), r#"{"password":"•••"}"#);
        assert_eq!(cleaned(&["a&b<c"], "<p>a&amp;b&lt;c</p>"), "<p>•••</p>");
    }

    #[test]
    fn hides_all_of_a_secret_that_has_another_in_it() {
        assert_eq!(cleaned(&["hunter", "hunter2!"], "hunter2! and hunter"), "••• and •••");
    }

    #[test]
    fn leaves_what_only_looks_like_a_secret() {
        assert_eq!(cleaned(&["123", "password", "\n"], "123 input[type=password]"), "123 input[type=password]");
        assert_eq!(cleaned(&["1234"], "1234, 12345, a1234, ?pin=%201234"), "•••, 12345, a1234, ?pin=%20•••");
        assert_eq!(cleaned(&["hunter 2"], "ahunter 22"), "a•••2");
        let code = "tests/admin/admin.spec.ts: admin('a'), no-admin";
        assert_eq!(cleaned(&["admin"], &format!("{code} is not admin.")), format!("{code} is not •••."));
    }

    #[test]
    fn hides_what_an_address_says_by_the_name_of_a_secret() {
        for (said, shown) in [
            ("GET http://a.test/b?token=abc&page=2#top", "GET http://a.test/b?token=•••&page=2#top"),
            ("fetch('/b?page=2&password=a%20b') failed", "fetch('/b?page=2&password=•••') failed"),
            ("/b?apiKey=1 /b?x-api-key=2 /b?key=3", "/b?apiKey=••• /b?x-api-key=••• /b?key=•••"),
            ("/b#access_token=ü.1&client_secret=2", "/b#access_token=•••&client_secret=•••"),
            ("<a href=\"/b?a=1&amp;token=abc\">", "<a href=\"/b?a=1&amp;token=•••\">"),
            (r#"{"url":"\"/b?token=abc\""}"#, r#"{"url":"\"/b?token=•••\""}"#),
        ] {
            assert_eq!(cleaned(&[], said), shown);
        }
        for said in
            ["/b?monkey=1&keys=2&tokens=3", "token=abc", "/b?token=&page=2", "`/b?token=${token}`", "a ? token = 1 : 2", "é=1"]
        {
            assert_eq!(cleaned(&[], said), said);
        }
        let mut listed = serde_json::json!([{ "name": "token", "value": "abc" }, { "name": "page", "value": "2" }]);
        Mask::default().clean_json(&mut listed);
        assert_eq!(listed, serde_json::json!([{ "name": "token", "value": HIDDEN }, { "name": "page", "value": "2" }]));
    }

    #[test]
    fn hides_a_title_until_it_is_known_to_be_none() {
        let mut mask = Mask::default();
        let clean = |mask: &Mask| {
            let mut said = "fill('Ada') failed".to_owned();
            mask.clean(&mut said);
            said
        };
        mask.hide("fill('Ada')", "fill('•••')", Some("Ada"));
        assert_eq!(clean(&mask), "fill('•••') (hidden: the field was not found) failed");
        mask.know("fill('Ada')", false);
        assert_eq!(clean(&mask), "fill('Ada') failed");
        mask.hide("fill('Ada')", "fill('•••')", Some("Ada"));
        mask.know("fill('Ada')", true);
        mask.begin(true, []);
        assert_eq!(clean(&mask), "fill('•••') failed");
        mask.begin(false, []);
        assert_eq!(clean(&mask), "fill('Ada') failed");
    }

    #[test]
    fn shows_a_title_as_soon_as_its_field_is_found() {
        let mut mask = Mask::default();
        let clean = |mask: &Mask| {
            let mut said = "fill('Ada'), type('Ada'), fill('hunter2')".to_owned();
            mask.clean(&mut said);
            said
        };
        mask.hide("fill('hunter2')", "fill('•••')", Some("hunter2"));
        mask.hide("fill('Ada')", "fill('•••')", Some("Ada"));
        mask.found("Ada", false);
        mask.found("hunter2", true);
        assert_eq!(clean(&mask), "fill('Ada'), type('Ada'), fill('•••')");
        // Which of the two it was about, nobody knows.
        mask.hide("fill('Ada')", "fill('•••')", Some("Ada"));
        mask.hide("type('Ada')", "type('•••')", Some("Ada"));
        mask.found("Ada", false);
        assert!(!clean(&mask).contains("Ada"));
    }

    #[test]
    fn takes_secrets_of_the_environment_by_name() {
        let env = [
            ("SHOP_PASSWORD", "correct horse"),
            ("STRIPE_API_KEY", "sk_live_1234"),
            ("token", "abcdefgh"),
            ("EVERYTEST_KEY", "everytest_key_1234"),
            ("TOKEN_LIMIT", "100000000"),
            ("USE_TOKEN", "true"),
        ];
        let env = env.map(|(name, value)| (name.to_owned(), value.to_owned()));
        let mut mask = Mask::default();
        mask.read_env(env.iter().map(|(name, value)| (name, value)));
        let mut said = "correct horse, sk_live_1234, abcdefgh, everytest_key_1234, 100000000, true".to_owned();
        mask.clean(&mut said);
        assert_eq!(said, "•••, •••, •••, •••, 100000000, true");
    }

    #[test]
    fn hides_secrets_in_json() {
        let mut mask = Mask::default();
        mask.add("hunter2");
        let mut said = serde_json::json!({ "a": ["hunter2", 1], "b": { "c": "is hunter2" } });
        mask.clean_json(&mut said);
        assert_eq!(said, serde_json::json!({ "a": [HIDDEN, 1], "b": { "c": "is •••" } }));
    }

    #[test]
    fn leaves_names_that_stand_in_their_files() {
        let file = std::env::temp_dir().join(format!("everytest-mask-{}.ts", std::process::id()));
        fs::write(&file, "test('reads a hunter2 twice'); test('hunter2'); test(`made with ${typed}`);").unwrap();
        let mut mask = Mask::default();
        mask.read_names(["reads a hunter2 twice", "hunter2", "made with hunter2"].map(|title| (title, file.as_path())));
        mask.add("hunter2");
        fs::remove_file(file).unwrap();
        let mut said = "hunter2: reads a hunter2 twice, made with hunter2, reads a hunter2 once".to_owned();
        mask.clean(&mut said);
        assert_eq!(said, "•••: reads a hunter2 twice, made with •••, reads a ••• once");
    }
}
