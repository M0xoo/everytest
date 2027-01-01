//! Keeps the values of secrets out of what a run prints and leaves.

use std::{
    borrow::Cow,
    collections::BTreeSet,
    fs, io,
    path::{Path, PathBuf},
};

use base64::{Engine, prelude::BASE64_STANDARD as BASE64};
use everytest_protocol::mask::HIDDEN;
use serde::{Serialize, de::DeserializeOwned};
use serde_json::Value;

use crate::zip::{self, Archive};

/// Shorter values are part of too many other words.
const SHORTEST: usize = 4;

#[derive(Default)]
pub struct Secrets {
    /// Every way in which a value can be written, the longest first, as one can be a part of another.
    written: Vec<String>,
}

impl Secrets {
    /// The secrets with these values, and the names of those that are too short to be hidden.
    pub fn new<'v>(values: impl Iterator<Item = (&'v str, &'v str)>) -> (Self, Vec<String>) {
        let mut written = BTreeSet::new();
        let mut short = Vec::new();
        for (name, value) in values {
            if value.len() < SHORTEST {
                short.push(name.to_owned());
                continue;
            }
            // One with several lines is printed line by line.
            for value in value.lines().filter(|line| line.len() >= SHORTEST).chain([value]) {
                let json = serde_json::Value::from(value).to_string();
                let json = json[1..json.len() - 1].to_owned();
                // An archive keeps what a trace has as JSON, and in that a request with JSON of its own.
                let twice = serde_json::Value::from(json.as_str()).to_string();
                let address: String = url::form_urlencoded::byte_serialize(value.as_bytes()).collect();
                let twice = twice[1..twice.len() - 1].to_owned();
                // Folders are named after tests.
                let words: Vec<_> =
                    value.split(|letter: char| !letter.is_alphanumeric()).filter(|word| !word.is_empty()).collect();
                let folder = words.join("-");
                if folder.len() >= SHORTEST {
                    written.insert(folder);
                }
                // As text of a page, in its attributes, and in reports in XML.
                let page = value.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
                let attribute = page.replace('"', "&quot;");
                written.extend([attribute.replace('\'', "&apos;"), attribute.replace('\'', "&#39;"), attribute, page]);
                written.extend([value.to_owned(), json, twice, address.replace('+', "%20"), address]);
            }
        }
        let mut written: Vec<_> = written.into_iter().collect();
        written.sort_by_key(|text| std::cmp::Reverse(text.len()));
        (Self { written }, short)
    }

    pub fn hide<'t>(&self, text: &'t str) -> Cow<'t, str> {
        let mut text = Cow::Borrowed(text);
        for value in &self.written {
            if text.contains(value.as_str()) {
                text = Cow::Owned(text.replace(value.as_str(), HIDDEN));
            }
        }
        text
    }

    /// The same without them, wherever in it they are.
    pub fn hide_all<T: Serialize + DeserializeOwned>(&self, said: T) -> T {
        if self.written.is_empty() {
            return said;
        }
        let Ok(mut value) = serde_json::to_value(&said) else { return said };
        if self.hide_value(&mut value) { serde_json::from_value(value).unwrap_or(said) } else { said }
    }

    /// Whether there was one.
    fn hide_value(&self, value: &mut Value) -> bool {
        match value {
            Value::String(text) => match self.hide(text) {
                Cow::Owned(hidden) => {
                    *text = hidden;
                    true
                }
                Cow::Borrowed(_) => false,
            },
            Value::Array(items) => items.iter_mut().fold(false, |had, item| self.hide_value(item) | had),
            Value::Object(fields) => fields.values_mut().fold(false, |had, field| self.hide_value(field) | had),
            _ => false,
        }
    }

    /// Hides them in files and folders, also in names. Answers what could not be cleaned.
    pub fn hide_in(&self, places: &[PathBuf]) -> Vec<PathBuf> {
        let mut left = Vec::new();
        if !self.written.is_empty() {
            places.iter().for_each(|place| self.clean(place, &mut left));
        }
        left
    }

    fn clean(&self, path: &Path, left: &mut Vec<PathBuf>) {
        let Ok(about) = fs::symlink_metadata(path) else { return };
        let cleaned = if about.is_dir() {
            fs::read_dir(path).map(|entries| entries.flatten().for_each(|entry| self.clean(&entry.path(), left)))
        } else if about.is_file() {
            self.clean_file(path)
        } else {
            Ok(())
        };
        let renamed = path.file_name().and_then(|name| name.to_str()).map_or(Ok(()), |name| match self.hide(name) {
            Cow::Owned(hidden) => fs::rename(path, path.with_file_name(hidden)),
            Cow::Borrowed(_) => Ok(()),
        });
        if cleaned.and(renamed).is_err() {
            left.push(path.to_owned());
        }
    }

    fn clean_file(&self, path: &Path) -> io::Result<()> {
        let content = fs::read(path)?;
        if let Some(hidden) = self.hide_bytes(&content)? {
            fs::write(path, hidden)?;
        }
        Ok(())
    }

    /// Hides them in the archives that a page has in itself.
    fn hide_inside<'t>(&self, page: &'t str) -> io::Result<Cow<'t, str>> {
        let mut parts = page.split(ARCHIVE);
        let mut new = parts.next().unwrap_or_default().to_owned();
        let mut has_some = false;
        for part in parts {
            let is_code = |letter: char| letter.is_ascii_alphanumeric() || "+/=".contains(letter);
            let (code, rest) = part.split_at(part.find(|letter| !is_code(letter)).unwrap_or(part.len()));
            // What only talks of one has nothing in it.
            let hidden = BASE64.decode(code).ok().map(|archive| self.hide_bytes(&archive)).transpose()?.flatten();
            has_some |= hidden.is_some();
            new.extend([ARCHIVE, &hidden.map_or_else(|| code.to_owned(), |hidden| BASE64.encode(hidden)), rest]);
        }
        Ok(if has_some { Cow::Owned(new) } else { Cow::Borrowed(page) })
    }

    /// `content` without them, or nothing if it has none.
    fn hide_bytes(&self, content: &[u8]) -> io::Result<Option<Vec<u8>>> {
        if content.starts_with(b"PK\x03\x04") {
            let files = zip::read(content).ok_or_else(|| io::Error::other("an archive that cannot be read"))?;
            let mut archive = Archive::default();
            let mut has_some = false;
            for (name, content) in files {
                let hidden = self.hide_bytes(&content)?;
                let new = self.hide(&name);
                has_some |= hidden.is_some() || new != name.as_str();
                archive.add(&new, hidden.as_deref().unwrap_or(&content));
            }
            return Ok(has_some.then(|| archive.finish()));
        }
        if let Ok(text) = std::str::from_utf8(content) {
            let text = self.hide_inside(text)?;
            let hidden = self.hide(&text);
            let has_some = matches!((&text, &hidden), (Cow::Owned(_), _) | (_, Cow::Owned(_)));
            return Ok(has_some.then(|| hidden.into_owned().into_bytes()));
        }
        // The length of a part can be written down in a file that is no text, so it stays.
        let mut hidden = None;
        for value in &self.written {
            let mut from = 0;
            while let Some(at) = find(hidden.as_deref().unwrap_or(content), value.as_bytes(), from) {
                hidden.get_or_insert_with(|| content.to_vec())[at..at + value.len()].fill(b'*');
                from = at + value.len();
            }
        }
        Ok(hidden)
    }
}

/// How a page begins what it has of an archive, such as Playwright's report.
const ARCHIVE: &str = "data:application/zip;base64,";

fn find(content: &[u8], wanted: &[u8], from: usize) -> Option<usize> {
    let first = *wanted.first()?;
    let mut at = from;
    loop {
        at += content.get(at..)?.iter().position(|byte| *byte == first)?;
        if content[at..].starts_with(wanted) {
            return Some(at);
        }
        at += 1;
    }
}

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

    const VALUE: &str = "p\"s's& wörd/47";

    #[test]
    fn hides_every_way_to_write_a_value() {
        let (secrets, short) = Secrets::new([("LONG", VALUE), ("PIN", "123"), ("KEY", "first line\nsecond line")].into_iter());
        assert_eq!(short, ["PIN"]);
        let json = serde_json::json!({ "a": VALUE });
        let nested = serde_json::json!({ "body": json.to_string() }).to_string();
        let address = url::Url::parse_with_params("http://a/", [("q", VALUE)]).unwrap().to_string();
        let xml = "<a b=\"p&quot;s&apos;s&amp; wörd/47\">".to_owned();
        let page = "<p>p\"s's&amp; wörd/47</p>".to_owned();
        let folder = "a-p-s-s-wörd-47-b".to_owned();
        for text in [VALUE.to_owned(), json.to_string(), nested, address, "x second line".to_owned(), folder, xml, page] {
            let hidden = secrets.hide(&text).into_owned();
            assert!(hidden.contains(HIDDEN) && !hidden.contains("rd") && !hidden.contains("second"), "{text} became {hidden}");
        }
        assert_eq!(secrets.hide("nothing here, 123"), "nothing here, 123");
    }

    #[test]
    fn hides_them_in_events() {
        let (secrets, _) = Secrets::new([("TOKEN", "token-4711")].into_iter());
        let event =
            secrets.hide_all(Box::new(crate::Event::Printed { text: "is token-4711".to_owned(), is_error: true, test: None }));
        assert!(matches!(*event, crate::Event::Printed { text, is_error: true, .. } if text == "is •••"));
    }

    #[test]
    fn cleans_texts_archives_other_files_and_names() {
        let folder = std::env::temp_dir().join(format!("everytest-secrets-{}", std::process::id()));
        fs::create_dir_all(folder.join("token-4711")).unwrap();
        fs::write(folder.join("token-4711/a.txt"), "is token-4711.").unwrap();
        fs::write(folder.join("binary"), b"\xff\x00token-4711\xfe").unwrap();
        fs::write(folder.join("same"), b"\xff\x00").unwrap();
        fs::write(folder.join("broken.zip"), b"PK\x03\x04token-4711").unwrap();
        let (mut inner, mut outer) = (Archive::default(), Archive::default());
        inner.add("trace", b"token-4711");
        outer.add("inner.zip", &inner.finish());
        fs::write(folder.join("outer.zip"), outer.finish()).unwrap();
        let page = |archive: &[u8]| format!("<b>{ARCHIVE}{}</b>, not {ARCHIVE}", BASE64.encode(archive));
        fs::write(folder.join("index.html"), page(&fs::read(folder.join("outer.zip")).unwrap())).unwrap();
        let (secrets, _) = Secrets::new([("TOKEN", "token-4711")].into_iter());
        assert_eq!(secrets.hide_in(std::slice::from_ref(&folder)), [folder.join("broken.zip")]);
        assert_eq!(fs::read_to_string(folder.join("•••/a.txt")).unwrap(), "is •••.");
        assert_eq!(fs::read(folder.join("binary")).unwrap(), b"\xff\x00**********\xfe");
        assert_eq!(fs::read(folder.join("same")).unwrap(), b"\xff\x00");
        let outer = zip::read(&fs::read(folder.join("outer.zip")).unwrap()).unwrap();
        assert_eq!(zip::read(&outer[0].1).unwrap(), [("trace".to_owned(), HIDDEN.as_bytes().to_vec())]);
        let clean = page(&fs::read(folder.join("outer.zip")).unwrap());
        assert_eq!(fs::read_to_string(folder.join("index.html")).unwrap(), clean);
        fs::remove_dir_all(folder).unwrap();
    }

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
