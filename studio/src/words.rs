//! Steps in plain words, and locators read from what the engine calls them.

use std::ops::Range;

use everytest_protocol::event::Seen;
use jiff::{ZonedDateTime, civil::Date};

/// One call of a chain such as `page.getByRole('link').click()`.
#[derive(Debug, Clone, PartialEq)]
pub struct Call<'a> {
    pub name: &'a str,
    pub arguments: &'a str,
    /// Where the call is in the chain, from its name to its last parenthesis.
    pub at: Range<usize>,
}

/// Where the call whose parenthesis opens at `open` ends.
fn closing(text: &str, open: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    let (mut depth, mut at) = (0, open);
    let mut before = b'(';
    while at < bytes.len() {
        match bytes[at] {
            quote @ (b'\'' | b'"' | b'`') => at = end_of(bytes, at, quote)?,
            b'/' if matches!(before, b'(' | b',' | b':' | b'[' | b'=') => at = end_of(bytes, at, b'/')?,
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            return Some(at);
        }
        if !bytes[at].is_ascii_whitespace() {
            before = bytes[at];
        }
        at += 1;
    }
    None
}

fn end_of(bytes: &[u8], from: usize, quote: u8) -> Option<usize> {
    let mut at = from + 1;
    while at < bytes.len() {
        match bytes[at] {
            b'\\' => at += 1,
            byte if byte == quote => return Some(at),
            _ => {}
        }
        at += 1;
    }
    None
}

fn is_name(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'$')
}

/// The calls of a chain in order, or nothing if `text` is not one.
pub fn chain(text: &str) -> Vec<Call<'_>> {
    let bytes = text.as_bytes();
    let (mut calls, mut at) = (Vec::new(), 0);
    while at < bytes.len() {
        let start = at;
        while at < bytes.len() && is_name(bytes[at]) {
            at += 1;
        }
        if at == start {
            return if at == 0 || text[at..].trim().is_empty() { calls } else { Vec::new() };
        }
        let name = &text[start..at];
        if bytes.get(at) == Some(&b'(') {
            let Some(end) = closing(text, at) else { return Vec::new() };
            calls.push(Call { name, arguments: &text[at + 1..end], at: start..end + 1 });
            at = end + 1;
        } else {
            calls.push(Call { name, arguments: "", at: start..at });
        }
        while bytes.get(at).is_some_and(|byte| byte.is_ascii_whitespace() || *byte == b'.') {
            at += 1;
        }
    }
    calls
}

/// The first string or regular expression in `arguments`, without its quotes.
fn literal(arguments: &str) -> Option<String> {
    let bytes = arguments.as_bytes();
    let from = bytes.iter().position(|byte| matches!(byte, b'\'' | b'"' | b'`' | b'/'))?;
    let end = end_of(bytes, from, bytes[from])?;
    let inside = &arguments[from + 1..end];
    if bytes[from] == b'/' {
        return Some(inside.trim_start_matches('^').trim_end_matches('$').to_owned());
    }
    let mut said = String::new();
    let mut letters = inside.chars();
    while let Some(letter) = letters.next() {
        match letter {
            '\\' => said.push(match letters.next() {
                Some('n') => ' ',
                Some(other) => other,
                None => '\\',
            }),
            other => said.push(other),
        }
    }
    Some(said)
}

fn called(arguments: &str) -> Option<String> {
    let at = arguments.find("name:")?;
    literal(&arguments[at..])
}

fn finds(name: &str) -> bool {
    name.starts_with("getBy") || matches!(name, "locator" | "frameLocator")
}

/// What a person would call the thing that `target` finds.
fn thing(target: &str) -> String {
    let calls = chain(target);
    let Some(at) = calls.iter().rposition(|call| finds(call.name)) else {
        return match calls.first() {
            Some(call) => format!("the {}", call.name),
            None => "it".to_owned(),
        };
    };
    let call = &calls[at];
    let first = literal(call.arguments).unwrap_or_default();
    let name = match call.name {
        "getByRole" => called(call.arguments).map_or_else(|| format!("the {first}"), |name| format!("“{name}”")),
        "locator" | "frameLocator" => first,
        _ => format!("“{first}”"),
    };
    match calls.get(at + 1).map(|call| (call.name, call.arguments)) {
        Some(("first", _)) => format!("the first {}", name.trim_start_matches("the ")),
        Some(("last", _)) => format!("the last {}", name.trim_start_matches("the ")),
        Some(("nth", at)) => match at.trim().parse::<u32>() {
            Ok(at) => format!("{name}, number {}", at + 1),
            Err(_) => name,
        },
        _ => name,
    }
}

/// `toBeChecked` as `be checked`.
fn spaced(name: &str) -> String {
    let mut words = String::new();
    for letter in name.chars() {
        if letter.is_uppercase() && !words.is_empty() {
            words.push(' ');
        }
        words.extend(letter.to_lowercase());
    }
    words
}

fn upper(words: &str) -> String {
    let mut letters = words.chars();
    letters.next().map(|first| first.to_uppercase().chain(letters).collect()).unwrap_or_default()
}

/// The step in plain words. `source` is the line it stands in, which knows what the title leaves out.
pub fn plain(title: &str, source: Option<&str>) -> String {
    let calls = chain(title);
    let (Some(first), Some(last)) = (calls.first(), calls.last()) else { return title.to_owned() };
    if !title.contains('(') {
        return title.to_owned();
    }
    let given = literal(last.arguments).or_else(|| {
        let source = source?;
        let at = source.find(&format!("{}(", last.name))? + last.name.len();
        literal(&source[at + 1..closing(source, at)?])
    });
    if first.name == "expect" {
        let what = thing(first.arguments);
        let is_not = calls.iter().any(|call| call.name == "not");
        let said = given.map(|given| format!("“{given}”"));
        return upper(&match (last.name, said) {
            ("toBeVisible", _) if is_not => format!("don’t see {what}"),
            ("toBeVisible", _) => format!("see {what}"),
            ("toHaveText" | "toHaveValue", Some(said)) => format!("{what} {} {said}", if is_not { "is not" } else { "is" }),
            ("toContainText", Some(said)) => format!("{what} {} {said}", if is_not { "is without" } else { "has" }),
            ("toHaveURL", Some(said)) => format!("the address is {said}"),
            ("toHaveTitle", Some(said)) => format!("the title is {said}"),
            ("toHaveCount", _) => format!("count {what}"),
            ("toHaveScreenshot" | "toMatchSnapshot" | "toMatchAriaSnapshot", _) => format!("compare {what}"),
            (name, _) => match name.strip_prefix("toBe") {
                Some(state) => format!("{what} is {}{}", if is_not { "not " } else { "" }, spaced(state)),
                None => format!("check {what}"),
            },
        });
    }
    let what = || thing(&title[..last.at.start]);
    let said = given.map(|given| format!("“{given}”"));
    match (last.name, said) {
        ("goto", said) => format!("Open {}", said.unwrap_or_else(|| "a page".to_owned())),
        ("fill" | "type" | "pressSequentially", Some(said)) if said == "“”" => format!("Clear {}", what()),
        ("fill" | "type" | "pressSequentially", Some(said)) => format!("Type {said}"),
        ("submit", Some(said)) => format!("Enter {said}"),
        ("press", Some(said)) => format!("Press {}", said.trim_matches(['“', '”'])),
        ("run", Some(said)) => format!("Run {said}"),
        ("click", _) => format!("Click {}", what()),
        ("tap", _) => format!("Tap {}", what()),
        ("dblclick", _) => format!("Double-click {}", what()),
        ("hover", _) => format!("Point at {}", what()),
        ("check", _) => format!("Tick {}", what()),
        ("uncheck", _) => format!("Untick {}", what()),
        ("selectOption", Some(said)) => format!("Choose {said}"),
        ("goBack", _) => "Go back".to_owned(),
        ("reload", _) => "Load the page again".to_owned(),
        (name, _) if calls.iter().any(|call| finds(call.name)) => format!("{} {}", upper(&spaced(name)), what()),
        (name, Some(said)) => format!("{} {said}", upper(&spaced(name))),
        (name, None) => upper(&spaced(name)),
    }
}

/// What the step looks for, as the test writes it.
fn target(title: &str) -> Option<&str> {
    let calls = chain(title);
    let (first, last) = (calls.first()?, calls.last()?);
    Some(if first.name == "expect" { first.arguments } else { title[..last.at.start].trim_end_matches('.') })
}

/// The locator of the step, or all of it where there is none.
pub fn locator(title: &str) -> &str {
    let is_found = |target: &&str| chain(target).iter().any(|call| finds(call.name));
    let found = target(title).filter(is_found).unwrap_or(title);
    found.strip_prefix("page.").filter(|rest| rest.contains('(')).unwrap_or(found)
}

/// The call that says what the step looks for: the last one that finds something.
fn finder(title: &str) -> Option<&str> {
    let target = target(title)?;
    let call = chain(target).into_iter().rfind(|call| finds(call.name))?;
    Some(&target[call.at])
}

/// Role and name of a line of an outline.
pub fn element(line: &str) -> (&str, Option<String>) {
    let line = line.trim_start();
    let (role, rest) = line.split_once(' ').unwrap_or((line, ""));
    let mut said = serde_json::Deserializer::from_str(rest).into_iter::<String>();
    (role, said.next().and_then(Result::ok))
}

/// What a field has in it, by its line of an outline.
pub fn value(line: &str) -> Option<String> {
    let (_, value) = line.split_once("[value ")?;
    serde_json::Deserializer::from_str(value).into_iter().next()?.ok()
}

/// The step for a list to choose from, in place of one that types into a field.
pub fn choice(code: &str) -> Option<String> {
    (code.contains("getByRole('combobox'") && code.contains(".fill(")).then(|| code.replace(".fill(", ".selectOption("))
}

/// As code.
pub fn written(text: &str) -> String {
    format!("'{}'", text.replace('\\', "\\\\").replace('\'', "\\'").replace('\n', "\\n"))
}

/// How a test finds the element that `line` of `seen` is about, and nothing else there.
pub fn locate(line: &str, at: Option<usize>, seen: &Seen) -> Option<String> {
    let line = line.trim();
    if seen.areas.is_empty() {
        // A line of a terminal is only text.
        return Some(format!("getByText({})", written(line)));
    }
    if line.starts_with('<') {
        return None;
    }
    let (role, name) = element(line);
    let others = seen.lines.iter().map(|line| element(line)).enumerate().filter(|(_, (other, _))| *other == role);
    let nth = |like: &[usize]| {
        let nth = at.and_then(|at| like.iter().position(|other| *other == at)).filter(|_| like.len() > 1);
        nth.map_or_else(String::new, |nth| format!(".nth({nth})"))
    };
    let Some(name) = name else {
        if let Some(id) = line[role.len()..].trim_start().strip_prefix('#') {
            return Some(format!("getByTestId({})", written(id.split(" [").next().unwrap_or(id))));
        }
        let like: Vec<_> = others.map(|(at, _)| at).collect();
        return (role != "element").then(|| format!("getByRole('{role}'){}", nth(&like)));
    };
    let others: Vec<_> = others.filter_map(|(at, (_, name))| Some((at, name?))).collect();
    let alike = others.iter().filter(|(_, other)| other.to_lowercase().contains(&name.to_lowercase())).count();
    let equal: Vec<_> = others.iter().filter(|(_, other)| *other == name).map(|(at, _)| *at).collect();
    let is_exact = alike > equal.len();
    let by = match role {
        "text" => Some("getByText"),
        "element" => Some("getByLabel"),
        _ => None,
    };
    let found = match (by, is_exact) {
        (Some(by), false) => format!("{by}({})", written(&name)),
        (Some(by), true) => format!("{by}({}, {{ exact: true }})", written(&name)),
        (None, false) => format!("getByRole('{role}', {{ name: {} }})", written(&name)),
        (None, true) => format!("getByRole('{role}', {{ name: {}, exact: true }})", written(&name)),
    };
    Some(found + &nth(&equal))
}

/// The smallest element of the screen at this point.
pub fn at_point(seen: &Seen, x: f64, y: f64) -> Option<usize> {
    let hit = |area: &[f64; 4]| x >= area[0] && y >= area[1] && x < area[0] + area[2] && y < area[1] + area[3];
    let areas = seen.areas.iter().enumerate().filter_map(|(at, area)| Some((at, (*area)?)));
    let size = |area: &[f64; 4]| area[2] * area[3];
    // Of two that are as large, the inner one comes last.
    areas.filter(|(_, area)| hit(area)).rev().min_by(|a, b| size(&a.1).total_cmp(&size(&b.1))).map(|(at, _)| at)
}

/// A change of the test that has the failed step look for something else.
#[derive(Debug, Clone, PartialEq)]
pub struct Fix {
    pub old: String,
    pub new: String,
    /// What the button that does it says.
    pub name: String,
    pub at: Range<usize>,
}

fn even(call: &str) -> String {
    call.chars()
        .filter(|letter| !letter.is_whitespace())
        .map(|letter| if matches!(letter, '"' | '`') { '\'' } else { letter })
        .collect()
}

/// Where a chain that begins at `from` ends, after `count` calls or all of them.
fn chain_end(source: &str, from: usize, count: usize) -> Option<usize> {
    let bytes = source.as_bytes();
    let mut end = closing(source, from + source[from..].find('(')?)? + 1;
    for _ in 1..count {
        let gap = |at: usize| at + source[at..].len() - source[at..].trim_start().len();
        let next = gap(end);
        if bytes.get(next) != Some(&b'.') {
            return (count == usize::MAX).then_some(end);
        }
        let name = gap(next + 1);
        let open = name + bytes[name..].iter().take_while(|byte| is_name(**byte)).count();
        end = if bytes.get(open) == Some(&b'(') { closing(source, open)? + 1 } else { open };
    }
    Some(end)
}

/// Finds the locator of the step at `line` (from 1) of `source`. It has to be there word for word, in that statement.
pub fn fix(title: &str, source: &str, line: u32, new: &str, name: &str) -> Option<Fix> {
    let target = target(title)?;
    let calls = chain(target);
    let last = calls.iter().rposition(|call| finds(call.name))?;
    // Which of several it is was counted on the whole screen, not in a part of it.
    if new.contains(".nth(") && calls[..last].iter().any(|call| finds(call.name)) {
        return None;
    }
    let old = &target[calls[last].at.start..];
    let mut lines: Vec<_> = source.split_inclusive('\n').take(line as usize).collect();
    lines.pop()?;
    let mut from: usize = lines.iter().map(|line| line.len()).sum();
    while source[from..].trim_start().starts_with('.')
        && let Some(above) = lines.pop()
    {
        from -= above.len();
    }
    let until = chain_end(source, from, usize::MAX)?;
    let opens = &old[..=old.find('(')?];
    let found = source[from..until].match_indices(opens).find_map(|(at, _)| {
        let start = from + at;
        let end = chain_end(source, start, calls.len() - last)?;
        (even(&source[start..end]) == even(old)).then_some(start..end)
    })?;
    Some(Fix { old: source[found.clone()].to_owned(), new: new.to_owned(), name: name.to_owned(), at: found })
}

/// The failure in a sentence or two.
pub fn failure(title: &str, message: &str, closest: Option<&str>) -> String {
    let message = &uncoloured(message);
    let first = message.lines().next().unwrap_or_default();
    let found_nothing = first.ends_with("no element matches");
    let Some(call) = finder(title).filter(|_| found_nothing) else {
        let said = first.split_once(": ").filter(|(name, _)| name.ends_with("Error")).map_or(first, |(_, said)| said);
        if said.starts_with("expect(") {
            // What it is about is in the step. What was there instead follows.
            let told = message.lines().skip(1).map(str::trim_end).take_while(|line| !line.starts_with("Call log"));
            let told: Vec<_> = told.filter(|line| !line.is_empty() && !line.starts_with("Locator")).take(6).collect();
            if !told.is_empty() {
                return told.join("\n");
            }
        }
        let said = said.strip_prefix(title).map_or(said, |rest| rest.trim_start_matches(':')).trim();
        let is_code = said.split(' ').next().is_some_and(|word| word.contains('('));
        return if is_code { said.to_owned() } else { upper(said) };
    };
    let call = &chain(call)[0];
    let said = match (call.name, called(call.arguments), literal(call.arguments)) {
        ("getByRole", Some(name), Some(role)) => format!("No {role} is called “{name}”."),
        ("getByRole", None, Some(role)) => format!("There is no {role}."),
        ("getByText", _, Some(text)) => format!("Nothing says “{text}”."),
        (_, _, Some(text)) => format!("Nothing matches “{text}”."),
        _ => "Nothing matches.".to_owned(),
    };
    match closest.map(element) {
        Some((role, Some(name))) => format!("{said} The closest is the {role} “{name}”."),
        _ => said,
    }
}

/// `text` without what tells a terminal about colours and the like.
pub fn uncoloured(text: &str) -> String {
    let mut parts = text.split("\u{1b}[");
    let first = parts.next().unwrap_or_default().to_owned();
    parts.fold(first, |said, part| said + part.trim_start_matches(|sign| matches!(sign, '0'..='?')).get(1..).unwrap_or_default())
}

/// The time it is. A test can set it.
pub fn now() -> ZonedDateTime {
    #[cfg(all(test, unix))]
    if let Some(now) = crate::tests::NOW.with_borrow(Clone::clone) {
        return now;
    }
    ZonedDateTime::now()
}

/// The day of `at`, seen from `today`.
pub fn day(at: &ZonedDateTime, today: Date) -> String {
    let day = at.date();
    match () {
        () if day == today => "Today".into(),
        () if today.yesterday().is_ok_and(|yesterday| day == yesterday) => "Yesterday".into(),
        () if day.year() == today.year() => at.strftime("%A, %-d %B").to_string(),
        () => at.strftime("%-d %B %Y").to_string(),
    }
}

/// A length of time the way people say it, in milliseconds.
pub fn time(ms: f64) -> String {
    match ms {
        ..999.5 => format!("{ms:.0}ms"),
        ..9_995.0 => format!("{:.2}s", ms / 1000.0),
        ..60_000.0 => format!("{:.1}s", ms / 1000.0),
        _ => format!("{}m {:.0}s", (ms / 60_000.0).floor(), (ms % 60_000.0) / 1000.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_read_like_sentences() {
        let cases = [
            ("page.goto('/')", None, "Open “/”"),
            ("page.getByRole('button', { name: 'Search' }).click()", None, "Click “Search”"),
            ("page.getByPlaceholder('Search the notes').fill('tide')", None, "Type “tide”"),
            ("page.locator('#r').getByRole('link', { name: /^Ada/ }).first().tap()", None, "Tap the first “Ada”"),
            (
                "expect(page.getByRole('heading')).toHaveText()",
                Some("  await expect(page.getByRole('heading')).toHaveText('Reading (all) of it');"),
                "The heading is “Reading (all) of it”",
            ),
            ("expect(terminal.getByText('Overwrite?')).not.toBeVisible()", None, "Don’t see “Overwrite?”"),
            ("expect(page.locator('#agree')).toBeChecked()", None, "#agree is checked"),
            ("terminal.submit('yes')", None, "Enter “yes”"),
            ("Before Hooks", None, "Before Hooks"),
            ("signs in (once)", None, "signs in (once)"),
        ];
        for (title, source, said) in cases {
            assert_eq!(plain(title, source), said);
        }
        assert_eq!(locator("page.getByText('a').click()"), "getByText('a')");
        assert_eq!(locator("page.goto('/')"), "goto('/')");
    }

    fn seen(lines: &[&str], areas: usize) -> Seen {
        let seen = serde_json::json!({
            "name": "page", "title": "", "url": null, "size": null, "lines": lines, "similar": [], "similar_areas": [],
            "areas": vec![[0, 0, 1, 1]; areas],
        });
        serde_json::from_value(seen).unwrap()
    }

    #[test]
    fn a_locator_finds_one_element_only() {
        let lines = [
            "button \"Save\"",
            "  button \"Save all\"",
            "button \"Save\"",
            "text \"It's here\"",
            "main",
            "textbox [value \"me\"]",
            "textbox [disabled]",
            "navigation #Shopping [selected]",
            "element \"Close\"",
            "<div class=\"card\">",
        ];
        let page = seen(&lines, lines.len());
        let found = |at: usize| locate(lines[at], Some(at), &page);
        let said = [
            (1, "getByRole('button', { name: 'Save all' })"),
            (2, "getByRole('button', { name: 'Save', exact: true }).nth(1)"),
            (3, "getByText('It\\'s here')"),
            (4, "getByRole('main')"),
            (6, "getByRole('textbox').nth(1)"),
            (7, "getByTestId('Shopping')"),
            (8, "getByLabel('Close')"),
        ];
        for (at, said) in said {
            assert_eq!(found(at).as_deref(), Some(said));
        }
        assert_eq!(found(9), None);
        let terminal = seen(&["total 12 \"files\""], 0);
        assert_eq!(locate("total 12 \"files\"", None, &terminal).as_deref(), Some("getByText('total 12 \"files\"')"));
    }

    fn fixed(source: &str, title: &str, line: u32, new: &str) -> Option<String> {
        let fix = fix(title, source, line, new, "Save")?;
        let mut fixed = source.to_owned();
        fixed.replace_range(fix.at, &fix.new);
        Some(fixed)
    }

    #[test]
    fn a_fix_replaces_only_the_locator_of_the_step() {
        const SAVE: &str = "getByRole('link', { name: 'Save' })";
        let source = "test('a', async () => {\n  await page.locator('#r')\n    .getByRole(\"link\", { name: 'Watch' })\n    .click();\n});\n";
        let title = "page.locator('#r').getByRole('link', { name: 'Watch' }).click()";
        let mended = source.replace("getByRole(\"link\", { name: 'Watch' })", SAVE);
        for line in [2, 4] {
            assert_eq!(fixed(source, title, line, SAVE).as_ref(), Some(&mended));
        }
        // The first of the links inside is not the first of the page.
        assert_eq!(fixed(source, title, 2, &format!("{SAVE}.nth(1)")), None);

        let title = "page.getByRole('link', { name: 'Watch' }).nth(1).click()";
        let source = "await page.getByRole('link', { name: 'Watch' }).nth(1).click()\n";
        assert_eq!(fixed(source, title, 1, SAVE).unwrap(), format!("await page.{SAVE}.click()\n"));
    }

    #[test]
    fn a_fix_leaves_other_statements_alone() {
        let title = "page.getByRole('button', { name: 'Watch' }).click()";
        let later = "await expect(page.getByRole('button', { name: 'Watch' })).toBeHidden()";
        for end in ["\n", ";\r\n", "; // now\n"] {
            assert_eq!(fixed(&format!("await save.click(){end}{later}{end}"), title, 1, "x()"), None);
        }
        assert_eq!(fixed("a();\n", title, 9, "x()"), None);
    }

    #[test]
    fn a_failure_says_what_is_there_instead() {
        let title = "page.getByRole('button', { name: 'Watch' }).click()";
        let message = format!("TimeoutError: {title}: no element matches");
        let said = failure(title, &message, Some("button \"Save\""));
        assert_eq!(said, "No button is called “Watch”. The closest is the button “Save”.");
        assert_eq!(failure("a()", "Error: a(): it broke\nmore", None), "It broke");
        let title = "expect(page.getByLabel('Password')).toHaveValue()";
        let message = format!(
            "Error: {title} failed\n\nLocator: a\nExpected: \"b\"\nReceived: \u{1b}[31m\"c\"\u{1b}[39m\nTimeout: 500ms\n\nCall log:\n  - d"
        );
        assert_eq!(failure(title, &message, None), "Expected: \"b\"\nReceived: \"c\"\nTimeout: 500ms");
        assert_eq!(failure("a()", "Error: b(1) is not there", None), "b(1) is not there");
    }
}
