//! Paths of a project, as they are on one computer or on another.

use std::path::Path;

use serde_json::Value;

/// The folder of a project here and there.
pub struct Folders {
    here: String,
    there: String,
}

impl Folders {
    pub fn new(here: &Path, there: &Path) -> Self {
        Self { here: here.to_string_lossy().into_owned(), there: there.to_string_lossy().into_owned() }
    }

    /// Text from there, with the paths they have here.
    pub fn home(&self, text: &str) -> String {
        moved(text, &self.there, &self.here)
    }

    /// Where a path from here is there.
    pub fn away(&self, path: &Path) -> String {
        moved(&path.to_string_lossy(), &self.here, &self.there)
    }

    /// The same for every text in a value.
    pub fn value_home(&self, value: &mut Value) {
        change(value, &|text| self.home(text));
    }

    /// Every text in a value from here, with the paths they have there.
    pub fn value_away(&self, value: &mut Value) {
        change(value, &|text| moved(text, &self.here, &self.there));
    }

    /// The text of a file in which paths may be written the way JSON does.
    pub fn file_home(&self, text: &str) -> String {
        let escaped = self.there.replace('\\', "\\\\");
        let text = if escaped == self.there { text.to_owned() } else { moved(text, &escaped, &self.here) };
        self.home(&text)
    }
}

fn change(value: &mut Value, how: &dyn Fn(&str) -> String) {
    match value {
        Value::String(text) => *text = how(text),
        Value::Array(items) => items.iter_mut().for_each(|item| change(item, how)),
        Value::Object(fields) => fields.values_mut().for_each(|field| change(field, how)),
        _ => {}
    }
}

/// Puts `to` wherever `from` is a whole folder, and writes the rest of such a path the way that side does.
fn moved(text: &str, from: &str, to: &str) -> String {
    let mut parts = text.split(from);
    let mut moved = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        if part.starts_with(|next: char| next.is_alphanumeric() || "-_.".contains(next)) {
            // Another folder, which only begins the same.
            moved.push_str(from);
            moved.push_str(part);
            continue;
        }
        moved.push_str(to);
        let (theirs, ours) = (separator(from), separator(to));
        let end = if theirs == ours {
            0
        } else {
            part.find(|next: char| next.is_whitespace() || "\"':)".contains(next)).unwrap_or(part.len())
        };
        moved.push_str(&part[..end].replace(theirs, ours));
        moved.push_str(&part[end..]);
    }
    moved
}

fn separator(path: &str) -> &'static str {
    match path {
        path if path.starts_with('/') => "/",
        path if path.contains(r"\\") => r"\\",
        _ => r"\",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moves_only_paths_of_the_project() {
        let folders = Folders::new(Path::new("/Users/me/shop"), Path::new("/home/ci/everytest/1/shop"));
        assert_eq!(folders.home("at /home/ci/everytest/1/shop/a.ts:3 in /home/ci/x"), "at /Users/me/shop/a.ts:3 in /home/ci/x");
        assert_eq!(folders.home("/home/ci/everytest/1/shop-2/a.ts"), "/home/ci/everytest/1/shop-2/a.ts");
        assert_eq!(folders.home("in /home/ci/everytest/1/shop"), "in /Users/me/shop");
        let mut options = serde_json::json!({ "filters": ["/Users/me/shop/a.ts"], "grep": null });
        folders.value_away(&mut options);
        assert_eq!(options["filters"][0], "/home/ci/everytest/1/shop/a.ts");
    }

    #[test]
    fn knows_how_windows_writes_paths() {
        let folders = Folders { here: "/Users/me/shop".to_owned(), there: r"C:\Users\ci\everytest\1\shop".to_owned() };
        assert_eq!(folders.home(r"at C:\Users\ci\everytest\1\shop\src\a.ts:3 \d"), r"at /Users/me/shop/src/a.ts:3 \d");
        assert_eq!(
            folders.file_home(r#"{"file":"C:\\Users\\ci\\everytest\\1\\shop\\a.ts"}"#),
            r#"{"file":"/Users/me/shop/a.ts"}"#
        );
        let mut away = Value::from("/Users/me/shop/src/a.ts");
        folders.value_away(&mut away);
        assert_eq!(away, r"C:\Users\ci\everytest\1\shop\src\a.ts");
    }
}
