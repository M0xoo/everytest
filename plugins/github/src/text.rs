//! Makes text from elsewhere harmless in what GitHub shows: as code it has no links, no pictures, no HTML, calls nobody by @name
//! and closes no issue.

/// As code in a line.
pub fn line(text: &str) -> String {
    let text = visible(text).split_whitespace().collect::<Vec<_>>().join(" ");
    let fence = "`".repeat(longest_run(&text) + 1);
    format!("{fence} {text} {fence}")
}

/// As code of its own, with at most `limit` letters.
pub fn block(text: &str, limit: usize) -> String {
    let text = visible(text);
    let mut short: String = text.chars().take(limit).collect();
    if short.len() < text.len() {
        short.push('…');
    }
    let fence = "`".repeat(longest_run(&short).max(2) + 1);
    format!("{fence}text\n{}\n{fence}", short.trim_end())
}

fn longest_run(text: &str) -> usize {
    text.split(|letter| letter != '`').map(str::len).max().unwrap_or_default()
}

/// Without the letters that nobody sees, or that change the order of others.
fn visible(text: &str) -> String {
    let is_hidden = |letter: &char| {
        letter.is_control() && !matches!(letter, '\n' | '\t')
            || matches!(letter, '\u{ad}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
            || matches!(letter, '\u{e0000}'..='\u{e0fff}')
    };
    text.chars().filter(|letter| !is_hidden(letter)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_gets_out_of_the_code() {
        assert_eq!(line("a\n```\n@all\u{202e}"), "```` a ``` @all ````");
        assert_eq!(block("````\n<b>\u{200b}fixes #1", 100), "`````text\n````\n<b>fixes #1\n`````");
        assert_eq!(block("abc", 2), "```text\nab…\n```");
    }
}
