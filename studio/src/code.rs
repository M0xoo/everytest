//! Colours for the code of a test.

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Part {
    Word,
    Text,
    Call,
    Remark,
}

/// The parts of each line that have a colour, as `(start, end, part)`.
pub type Line = Vec<(usize, usize, Part)>;

const WORDS: &[&str] = &[
    "as",
    "async",
    "await",
    "break",
    "case",
    "catch",
    "class",
    "const",
    "continue",
    "default",
    "do",
    "else",
    "export",
    "extends",
    "false",
    "finally",
    "for",
    "from",
    "function",
    "if",
    "import",
    "in",
    "instanceof",
    "interface",
    "let",
    "new",
    "null",
    "of",
    "return",
    "static",
    "switch",
    "this",
    "throw",
    "true",
    "try",
    "type",
    "typeof",
    "undefined",
    "var",
    "void",
    "while",
    "yield",
];

pub fn colour(source: &str) -> Vec<Line> {
    let mut open = None;
    source.lines().map(|line| colour_line(line, &mut open)).collect()
}

/// `open` is what a line before left open: a comment or a template.
fn colour_line(line: &str, open: &mut Option<&'static str>) -> Line {
    let bytes = line.as_bytes();
    let (mut parts, mut at) = (Line::new(), 0);
    let until = |from: usize, end: &str| line[from..].find(end).map(|found| from + found + end.len());
    while at < bytes.len() {
        let start = at;
        if let Some(end) = *open {
            at = until(at, end).inspect(|_| *open = None).unwrap_or(bytes.len());
            parts.push((start, at, if end == "`" { Part::Text } else { Part::Remark }));
            continue;
        }
        let rest = &line[at..];
        if rest.starts_with("//") {
            parts.push((at, bytes.len(), Part::Remark));
            break;
        } else if rest.starts_with("/*") {
            *open = Some("*/");
        } else if bytes[at] == b'`' {
            at += 1;
            at = until(at, "`").unwrap_or_else(|| {
                *open = Some("`");
                bytes.len()
            });
            parts.push((start, at, Part::Text));
        } else if let quote @ (b'\'' | b'"') = bytes[at] {
            at += 1;
            while at < bytes.len() && bytes[at] != quote {
                at += if bytes[at] == b'\\' { 2 } else { 1 };
            }
            at = (at + 1).min(bytes.len());
            parts.push((start, at, Part::Text));
        } else if bytes[at] == b'/' && line[..at].trim_end().ends_with(['(', ',', ':', '=']) {
            let end = until(at + 1, "/").unwrap_or(bytes.len());
            at = end;
            parts.push((start, at, Part::Text));
        } else if bytes[at].is_ascii_alphabetic() || matches!(bytes[at], b'_' | b'$') {
            while at < bytes.len() && (bytes[at].is_ascii_alphanumeric() || matches!(bytes[at], b'_' | b'$')) {
                at += 1;
            }
            let word = &line[start..at];
            if WORDS.contains(&word) && !line[..start].ends_with('.') {
                parts.push((start, at, Part::Word));
            } else if bytes.get(at) == Some(&b'(') {
                parts.push((start, at, Part::Call));
            }
        } else {
            at += rest.chars().next().map_or(1, char::len_utf8);
        }
    }
    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_words_calls_and_text() {
        let lines = colour("await page.goto('/é'); // go\n`a\nb` /* c\nd */ if");
        assert_eq!(lines[0], [(0, 5, Part::Word), (11, 15, Part::Call), (16, 21, Part::Text), (24, 29, Part::Remark)]);
        assert_eq!(lines[1], [(0, 2, Part::Text)]);
        assert_eq!(lines[2], [(0, 2, Part::Text), (3, 7, Part::Remark)]);
        assert_eq!(lines[3], [(0, 4, Part::Remark), (5, 7, Part::Word)]);
    }
}
