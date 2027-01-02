//! `text == 'Add' AND enabled == true`, and chains of classes such as `**/android.widget.Button[2]`.

use std::{borrow::Cow, cmp::Ordering};

use regress::Regex;
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

use crate::{
    failure::{Failure, Result},
    tree::{Node, Tree},
    ui_selector::whole,
};

#[derive(Debug, Clone, PartialEq)]
pub enum Term {
    Attribute(&'static str),
    /// The left, top, right, bottom, width or height.
    Side(usize),
    Nothing,
    Bool(bool),
    Number(f64),
    Text(String),
    Several(Vec<Term>),
}

/// What a term is for an element.
enum Is<'a> {
    Nothing,
    Bool(bool),
    Number(f64),
    Text(Cow<'a, str>),
}

/// How texts are compared: whether the case and the marks of the letters are the same to it.
#[derive(Debug, Clone, Copy, Default)]
pub struct Alike {
    case: bool,
    marks: bool,
}

#[derive(Debug)]
pub enum How {
    Order(&'static [Ordering]),
    Unequal,
    Between,
    In,
    Begins(Alike),
    Contains(Alike),
    Ends(Alike),
    Fits(Alike, Regex),
}

#[derive(Debug)]
pub enum Predicate {
    Always(bool),
    Not(Box<Predicate>),
    All(Vec<Predicate>),
    Any(Vec<Predicate>),
    Compare(Term, How, Term),
}

const SIDES: &[&str] = &["bounds.left", "bounds.top", "bounds.right", "bounds.bottom", "bounds.width", "bounds.height"];

/// The attributes that stay a text, also when they say `true` or `5`.
const TEXTS: &[&str] = &[
    "class",
    "container-title",
    "content-desc",
    "error",
    "hint",
    "label",
    "name",
    "package",
    "pane-title",
    "resource-id",
    "text",
    "tooltip-text",
    "type",
    "value",
];

const RESERVED: &[&str] = &[
    "AND",
    "OR",
    "IN",
    "NOT",
    "ALL",
    "ANY",
    "SOME",
    "NONE",
    "LIKE",
    "CASEINSENSITIVE",
    "CI",
    "MATCHES",
    "CONTAINS",
    "BEGINSWITH",
    "ENDSWITH",
    "BETWEEN",
    "NULL",
    "NIL",
    "SELF",
    "TRUE",
    "YES",
    "FALSE",
    "NO",
    "FIRST",
    "LAST",
    "SIZE",
    "ANYKEY",
    "SUBQUERY",
    "CAST",
    "TRUEPREDICATE",
    "FALSEPREDICATE",
];

impl Term {
    fn of<'a>(&'a self, node: &'a Node) -> Is<'a> {
        match self {
            Self::Attribute(name) => match node.get(name) {
                None => Is::Nothing,
                Some(value) if TEXTS.contains(name) => Is::Text(value.into()),
                Some("true") => Is::Bool(true),
                Some("false") => Is::Bool(false),
                Some(value) => value.parse().map_or_else(|_| Is::Text(value.into()), Is::Number),
            },
            Self::Side(side) => {
                let bounds = node.get("bounds").unwrap_or_default();
                let sides: Vec<f64> = bounds.split(['[', ']', ',']).filter_map(|side| side.parse().ok()).collect();
                let [left, top, right, bottom] = sides[..] else { return Is::Nothing };
                Is::Number([left, top, right, bottom, right - left, bottom - top][*side])
            }
            Self::Nothing | Self::Several(_) => Is::Nothing,
            Self::Bool(is) => Is::Bool(*is),
            Self::Number(number) => Is::Number(*number),
            Self::Text(text) => Is::Text(text.into()),
        }
    }
}

impl Is<'_> {
    fn number(&self) -> Option<f64> {
        match self {
            Self::Bool(is) => Some(f64::from(u8::from(*is))),
            Self::Number(number) => Some(*number),
            Self::Nothing | Self::Text(_) => None,
        }
    }

    fn text(&self) -> Option<Cow<'_, str>> {
        match self {
            Self::Nothing => None,
            Self::Bool(is) => Some(is.to_string().into()),
            Self::Number(number) => Some(number.to_string().into()),
            Self::Text(text) => Some((&**text).into()),
        }
    }

    fn order(&self, other: &Self) -> Option<Ordering> {
        match (self, other) {
            (Self::Nothing, Self::Nothing) => Some(Ordering::Equal),
            (Self::Text(_), _) | (_, Self::Text(_)) => Some(self.text()?.cmp(&other.text()?)),
            _ => self.number()?.partial_cmp(&other.number()?),
        }
    }
}

impl Alike {
    fn told(self, text: &str) -> String {
        let text =
            if self.marks { text.nfd().filter(|character| !is_combining_mark(*character)).collect() } else { text.to_owned() };
        if self.case { text.to_lowercase() } else { text }
    }
}

impl Predicate {
    pub fn fits(&self, node: &Node) -> bool {
        match self {
            Self::Always(is) => *is,
            Self::Not(inner) => !inner.fits(node),
            Self::All(several) => several.iter().all(|one| one.fits(node)),
            Self::Any(several) => several.iter().any(|one| one.fits(node)),
            Self::Compare(left, how, right) => {
                let is = left.of(node);
                let order = |other: &Term| is.order(&other.of(node));
                let several = if let Term::Several(several) = right { &**several } else { &[] };
                let texts = |alike: &Alike, fits: fn(&str, &str) -> bool| {
                    let other = right.of(node);
                    is.text().zip(other.text()).is_some_and(|(text, other)| fits(&alike.told(&text), &alike.told(&other)))
                };
                match how {
                    How::Order(wanted) => order(right).is_some_and(|order| wanted.contains(&order)),
                    How::Unequal => order(right) != Some(Ordering::Equal),
                    How::In => several.iter().any(|one| order(one) == Some(Ordering::Equal)),
                    How::Between => {
                        order(&several[0]).is_some_and(Ordering::is_ge) && order(&several[1]).is_some_and(Ordering::is_le)
                    }
                    How::Begins(alike) => texts(alike, |text, other| text.starts_with(other)),
                    How::Contains(alike) => texts(alike, |text, other| text.contains(other)),
                    How::Ends(alike) => texts(alike, |text, other| text.ends_with(other)),
                    How::Fits(alike, pattern) => {
                        let alike = Alike { case: false, ..*alike };
                        is.text().is_some_and(|text| pattern.find(&alike.told(&text)).is_some())
                    }
                }
            }
        }
    }
}

/// What the source calls an attribute that a test may call something else as well.
pub type Known = fn(&str) -> Option<&'static str>;

struct Reader<'a> {
    text: &'a str,
    rest: &'a str,
    known: Known,
}

impl<'a> Reader<'a> {
    fn wrong(&self, why: &str) -> Failure {
        Failure::selector(format!("`{}` cannot be read: {why}, at `{}`", self.text, self.rest))
    }

    fn take(&mut self, sign: &str) -> bool {
        let next = self.rest.trim_start().strip_prefix(sign);
        self.rest = next.unwrap_or(self.rest);
        next.is_some()
    }

    fn need(&mut self, sign: &str) -> Result<()> {
        if self.take(sign) { Ok(()) } else { Err(self.wrong(&format!("a `{sign}` is missing"))) }
    }

    fn word(&self) -> &'a str {
        let rest = self.rest.trim_start();
        let is_in = |next: char| next.is_alphanumeric() || matches!(next, '_' | '-' | '.');
        &rest[..rest.find(|next| !is_in(next)).unwrap_or(rest.len())]
    }

    fn take_word(&mut self, wanted: &str) -> bool {
        let word = self.word();
        word.eq_ignore_ascii_case(wanted) && self.take(word)
    }

    fn any(&mut self) -> Result<Predicate> {
        let mut several = vec![self.all()?];
        while self.take("||") || self.take_word("OR") {
            several.push(self.all()?);
        }
        Ok(if several.len() == 1 { several.remove(0) } else { Predicate::Any(several) })
    }

    fn all(&mut self) -> Result<Predicate> {
        let mut several = vec![self.one()?];
        while self.take("&&") || self.take_word("AND") {
            several.push(self.one()?);
        }
        Ok(if several.len() == 1 { several.remove(0) } else { Predicate::All(several) })
    }

    fn one(&mut self) -> Result<Predicate> {
        if self.take("!") || self.take_word("NOT") {
            return Ok(Predicate::Not(Box::new(self.one()?)));
        }
        if self.take("(") {
            let inner = self.any()?;
            self.need(")")?;
            return Ok(inner);
        }
        if self.take_word("TRUEPREDICATE") {
            return Ok(Predicate::Always(true));
        }
        if self.take_word("FALSEPREDICATE") {
            return Ok(Predicate::Always(false));
        }
        let left = self.term()?;
        if !matches!(left, Term::Attribute(_) | Term::Side(_)) {
            return Err(self.wrong("an attribute has to come first"));
        }
        self.compared(left)
    }

    fn compared(&mut self, left: Term) -> Result<Predicate> {
        const SIGNS: &[(&str, &[Ordering])] = &[
            ("==", &[Ordering::Equal]),
            (">=", &[Ordering::Greater, Ordering::Equal]),
            ("=>", &[Ordering::Greater, Ordering::Equal]),
            ("<=", &[Ordering::Less, Ordering::Equal]),
            ("=<", &[Ordering::Less, Ordering::Equal]),
            ("=", &[Ordering::Equal]),
            (">", &[Ordering::Greater]),
            ("<", &[Ordering::Less]),
        ];
        let how = if self.take("!=") || self.take("<>") {
            How::Unequal
        } else if let Some((_, wanted)) = SIGNS.iter().find(|(sign, _)| self.take(sign)) {
            How::Order(wanted)
        } else {
            let word = self.word();
            self.take(word);
            match &*word.to_ascii_uppercase() {
                "BETWEEN" => How::Between,
                "IN" => How::In,
                "BEGINSWITH" => How::Begins(self.alike()?),
                "CONTAINS" => How::Contains(self.alike()?),
                "ENDSWITH" => How::Ends(self.alike()?),
                name @ ("LIKE" | "MATCHES") => {
                    let alike = self.alike()?;
                    let right = self.term()?;
                    let Term::Text(pattern) = &right else { return Err(self.wrong(&format!("`{name}` needs a text"))) };
                    let marks = Alike { case: false, ..alike };
                    let pattern = marks.told(pattern);
                    let (pattern, flags) = if name == "LIKE" { (like(&pattern), "s") } else { (pattern, "") };
                    let flags = format!("{flags}{}", if alike.case { "i" } else { "" });
                    return Ok(Predicate::Compare(left, How::Fits(alike, whole(&pattern, &flags)?), right));
                }
                _ => return Err(self.wrong("a comparison such as `==` is missing")),
            }
        };
        let right = self.term()?;
        match (&how, &right) {
            (How::Between, Term::Several(several)) if several.len() == 2 => {}
            (How::Between, _) => return Err(self.wrong("`BETWEEN` needs two values in `{}`")),
            (How::In, Term::Several(_)) => {}
            (How::In, _) => return Err(self.wrong("`IN` needs values in `{}`")),
            (_, Term::Several(_)) => return Err(self.wrong("only `IN` and `BETWEEN` take several values")),
            _ => {}
        }
        Ok(Predicate::Compare(left, how, right))
    }

    fn alike(&mut self) -> Result<Alike> {
        if !self.take("[") {
            return Ok(Alike::default());
        }
        let (letters, rest) = self.rest.split_once(']').ok_or_else(|| self.wrong("a `]` is missing"))?;
        let letters = letters.to_ascii_lowercase();
        if letters.is_empty() || !letters.chars().all(|letter| matches!(letter, 'c' | 'd')) {
            return Err(self.wrong("only `c` and `d` can be in the brackets"));
        }
        self.rest = rest;
        Ok(Alike { case: letters.contains('c'), marks: letters.contains('d') })
    }

    fn term(&mut self) -> Result<Term> {
        self.rest = self.rest.trim_start();
        if self.take("{") {
            let mut several = Vec::new();
            while !self.take("}") {
                if !several.is_empty() {
                    self.need(",")?;
                }
                several.push(self.term()?);
            }
            return Ok(Term::Several(several));
        }
        if let Some(quote) = self.rest.chars().next().filter(|next| matches!(next, '"' | '\'')) {
            return self.quoted(quote).map(Term::Text);
        }
        if self.rest.starts_with('\\') {
            let mut characters = self.rest[1..].chars();
            let number = code(&mut characters).ok_or_else(|| self.wrong("a number cannot be read"))?;
            self.rest = characters.as_str();
            return Ok(Term::Number(f64::from(number)));
        }
        if self.rest.starts_with(|next: char| next.is_ascii_digit() || matches!(next, '-' | '+' | '.')) {
            return self.number();
        }
        let is_escaped = self.take("#");
        let word = self.word();
        let known = RESERVED.iter().find(|known| !is_escaped && word.eq_ignore_ascii_case(known));
        let term = match known {
            Some(&"NULL" | &"NIL") => Term::Nothing,
            Some(&"TRUE" | &"YES") => Term::Bool(true),
            Some(&"FALSE" | &"NO") => Term::Bool(false),
            Some(_) => return Err(self.wrong("a value was expected")),
            None => {
                let side = SIDES.iter().position(|side| *side == word).map(Term::Side);
                let known = || if word == "index" { Some("index") } else { (self.known)(word).filter(|name| *name != "bounds") };
                side.or_else(|| known().map(Term::Attribute))
                    .ok_or_else(|| self.wrong(&format!("the attribute `{word}` is not known here")))?
            }
        };
        self.take(word);
        Ok(term)
    }

    fn number(&mut self) -> Result<Term> {
        let mut end = 0;
        for (at, next) in self.rest.char_indices() {
            let is_sign = matches!(next, '-' | '+') && (at == 0 || self.rest[..at].ends_with(['e', 'E']));
            if !(is_sign || next.is_ascii_digit() || matches!(next, '.' | 'e' | 'E')) {
                break;
            }
            end = at + 1;
        }
        let number = self.rest[..end].parse().map_err(|_| self.wrong("a number cannot be read"))?;
        self.rest = &self.rest[end..];
        Ok(Term::Number(number))
    }

    fn quoted(&mut self, quote: char) -> Result<String> {
        let mut text = String::new();
        let mut characters = self.rest[1..].chars();
        while let Some(next) = characters.next() {
            if next == quote {
                self.rest = characters.as_str();
                return Ok(text);
            }
            if next != '\\' {
                text.push(next);
                continue;
            }
            let mut ahead = characters.clone();
            if let Some(character) = code(&mut ahead).and_then(char::from_u32) {
                text.push(character);
                characters = ahead;
                continue;
            }
            match characters.next() {
                Some('n') => text.push('\n'),
                Some('t') => text.push('\t'),
                Some('r') => text.push('\r'),
                Some(sign @ ('\\' | '\'' | '"')) => text.push(sign),
                Some(_) => return Err(self.wrong("a backslash in a text is written as two")),
                None => break,
            }
        }
        Err(self.wrong("a text does not end"))
    }
}

/// The number of `xAB` or `uABCD`.
fn code(characters: &mut std::str::Chars) -> Option<u32> {
    let digits = match characters.next()? {
        'x' | 'X' => 2,
        'u' | 'U' => 4,
        _ => return None,
    };
    let code = characters.as_str().get(..digits).filter(|code| code.chars().all(|digit| digit.is_ascii_hexdigit()))?;
    characters.nth(digits - 1);
    u32::from_str_radix(code, 16).ok()
}

fn like(pattern: &str) -> String {
    let mut found = String::new();
    for character in pattern.chars() {
        match character {
            '?' => found.push('.'),
            '*' => found.push_str(".*"),
            sign if sign.is_ascii_punctuation() && !matches!(sign, '_' | '-') => found.extend(['\\', sign]),
            other => found.push(other),
        }
    }
    found
}

pub fn read(text: &str, known: Known) -> Result<Predicate> {
    let mut reader = Reader { text, rest: text, known };
    let predicate = reader.any()?;
    if reader.rest.trim().is_empty() { Ok(predicate) } else { Err(reader.wrong("it goes on after its end")) }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Axis {
    Children,
    Descendants,
    Parent,
    Ancestors,
    Following,
    Preceding,
    Siblings,
}

#[derive(Debug)]
struct Step {
    axis: Axis,
    class: Option<String>,
    /// Those for the element, and those for something in it.
    own: Vec<Predicate>,
    inner: Vec<Predicate>,
    position: Option<isize>,
}

fn steps(text: &str, known: Known) -> Result<Vec<Step>> {
    let mut reader = Reader { text, rest: text.trim(), known };
    let mut steps = Vec::new();
    loop {
        let is_deep = reader.take("**/");
        let axes =
            [("..", Axis::Parent), ("^", Axis::Ancestors), (">", Axis::Following), ("<", Axis::Preceding), ("~", Axis::Siblings)];
        let axis = axes.iter().find(|(sign, _)| reader.take(sign)).map(|(_, axis)| *axis);
        if is_deep && axis.is_some() {
            return Err(reader.wrong("`**/` needs a class"));
        }
        let axis = axis.unwrap_or(if is_deep { Axis::Descendants } else { Axis::Children });
        let mut step = Step { axis, class: None, own: Vec::new(), inner: Vec::new(), position: None };
        if axis != Axis::Parent {
            let end = reader.rest.find(['[', '/']).unwrap_or(reader.rest.len());
            let class = reader.rest[..end].trim();
            if class.is_empty() || (class.contains('*') && class != "*") {
                return Err(reader.wrong("a class or `*` is missing"));
            }
            step.class = (class != "*").then(|| class.to_owned());
            reader.rest = &reader.rest[end..];
            while step.position.is_none() && reader.take("[") {
                filter(&mut reader, &mut step)?;
            }
        }
        steps.push(step);
        if reader.rest.is_empty() {
            return Ok(steps);
        }
        reader.need("/")?;
    }
}

fn filter(reader: &mut Reader, step: &mut Step) -> Result<()> {
    let Some(quote) = reader.rest.chars().next().filter(|next| matches!(next, '`' | '$')) else {
        let (number, rest) = reader.rest.split_once(']').ok_or_else(|| reader.wrong("a `]` is missing"))?;
        let position = number.parse().ok().filter(|position| *position != 0);
        step.position = Some(position.ok_or_else(|| reader.wrong("a position is a number, and not 0"))?);
        reader.rest = rest;
        return Ok(());
    };
    let mut predicate = String::new();
    let mut characters = reader.rest[1..].chars();
    loop {
        match characters.next() {
            Some(next) if next == quote => {
                if !characters.as_str().starts_with(quote) {
                    break;
                }
                characters.next();
                predicate.push(quote);
            }
            Some(next) => predicate.push(next),
            None => return Err(reader.wrong(&format!("a `{quote}` is missing"))),
        }
    }
    reader.rest = characters.as_str();
    reader.need("]")?;
    let predicate = read(&predicate, reader.known)?;
    if quote == '`' {
        step.own.push(predicate)
    } else {
        step.inner.push(predicate)
    }
    Ok(())
}

/// What a chain of classes leads to from an element, or from what holds the windows.
pub fn follow(tree: &Tree, chain: &str, from: usize, known: Known) -> Result<Vec<usize>> {
    let mut found = vec![from];
    for step in steps(chain, known)? {
        let mut next = Vec::new();
        for start in found {
            let siblings = || tree.nodes[start].parent.into_iter().flat_map(|parent| tree.children(parent));
            let reached: Vec<usize> = match step.axis {
                Axis::Children => tree.children(start).collect(),
                Axis::Descendants => (start + 1..tree.nodes[start].end).collect(),
                Axis::Parent => tree.nodes[start].parent.into_iter().collect(),
                Axis::Ancestors => tree.around(start).collect(),
                Axis::Following => siblings().filter(|other| *other > start).collect(),
                Axis::Preceding => {
                    let before: Vec<usize> = siblings().filter(|other| *other < start).collect();
                    before.into_iter().rev().collect()
                }
                Axis::Siblings => siblings().filter(|other| *other != start).collect(),
            };
            for index in reached {
                let node = &tree.nodes[index];
                let within = &tree.nodes[index + 1..node.end];
                if !node.key.is_empty()
                    && step.class.as_deref().is_none_or(|class| node.get("class").unwrap_or(&node.name) == class)
                    && step.own.iter().all(|predicate| predicate.fits(node))
                    && step.inner.iter().all(|predicate| within.iter().any(|inner| predicate.fits(inner)))
                    && !next.contains(&index)
                {
                    next.push(index);
                }
            }
        }
        if let Some(position) = step.position {
            let place =
                if position > 0 { Some(position.unsigned_abs() - 1) } else { next.len().checked_sub(position.unsigned_abs()) };
            next = place.and_then(|place| next.get(place).copied()).into_iter().collect();
        }
        found = next;
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::android::known;
    use crate::tree::tests::tree;

    fn screen() -> Tree {
        let mut tree = tree(&[
            (0, "hierarchy", &[]),
            (1, "frame", &[("class", "Frame"), ("text", ""), ("bounds", "[0,0][100,200]")]),
            (2, "list", &[("class", "List"), ("text", ""), ("scrollable", "true"), ("drawing-order", "12")]),
            (3, "row", &[("class", "Row"), ("text", "Item 1"), ("enabled", "true"), ("content-desc", "true")]),
            (3, "row", &[("class", "Row"), ("text", "Café (2)"), ("enabled", "false"), ("bounds", "[10,20][30,60]")]),
            (3, "row", &[("class", "Row"), ("text", "it's $5"), ("enabled", "true")]),
            (2, "button", &[("class", "Button"), ("text", "Add"), ("enabled", "true"), ("hint", "a\nb")]),
        ]);
        tree.nodes[0].key.clear();
        tree
    }

    fn fitting(predicate: &str) -> Vec<usize> {
        let predicate = read(predicate, known).unwrap();
        let nodes = screen().nodes;
        (1..nodes.len()).filter(|node| predicate.fits(&nodes[*node])).collect()
    }

    #[test]
    fn compares() {
        for (predicate, expected) in [
            ("text == 'Add'", &[6][..]),
            ("text = \"Add\"", &[6]),
            ("enabled == true and text <> 'Add'", &[3, 5]),
            ("enabled == NO", &[4]),
            ("enabled == 1 && NOT class = 'Row'", &[6]),
            ("!(class == 'Row' || class == 'Button') AND TRUEPREDICATE", &[1, 2]),
            ("text == 'Add' OR class == 'Row' AND enabled == false", &[4, 6]),
            ("FALSEPREDICATE", &[]),
            ("content-desc == NULL AND class == 'Row'", &[4, 5]),
            ("content-desc != nil", &[3]),
            ("contentDescription == 'true'", &[3]),
            ("bounds.width >= 20 AND bounds.height < 4.1e1", &[4]),
            ("bounds.width => 20 AND bounds.right BETWEEN {30, 99}", &[4]),
            ("drawingOrder == \\x0C", &[2]),
            ("text IN {'Add', 'Item 1'}", &[3, 6]),
            ("text BEGINSWITH 'item'", &[]),
            ("text BEGINSWITH[c] 'item'", &[3]),
            ("text CONTAINS[cd] 'CAFE'", &[4]),
            ("text ENDSWITH '(2)'", &[4]),
            ("text LIKE '*(?)'", &[4]),
            ("text LIKE[c] 'a??'", &[6]),
            ("text MATCHES 'Item \\\\d'", &[3]),
            ("text MATCHES 'tem'", &[]),
            ("text == 'it\\'s $5'", &[5]),
            ("hint == 'a\\nb'", &[6]),
            ("text == '\\u0041dd'", &[6]),
        ] {
            assert_eq!(fitting(predicate), expected, "{predicate}");
        }
    }

    #[test]
    fn names_what_it_cannot_read() {
        for wrong in [
            "",
            "text",
            "text ==",
            "text == 'a",
            "txet == 'a'",
            "bounds == 'a'",
            "text == 'a' b",
            "text IN 'a'",
            "text BETWEEN {1}",
            "text LIKE enabled",
            "text CONTAINS[x] 'a'",
            "text == {'a'}",
            "(text == 'a'",
            "contains == 'a'",
            "text MATCHES '('",
            "text MATCHES 'Item \\d'",
            "'Add' == text",
        ] {
            assert!(read(wrong, known).is_err(), "{wrong}");
        }
        for wrong in ["", "Row[0]", "Row[a]", "Row[1][2]", "Ro*", "**/", "**/..", "..[1]", "Row/", "Row[`text == 'a'`", "Row[``]"]
        {
            assert!(steps(wrong, known).is_err(), "{wrong}");
        }
    }

    #[test]
    fn follows_a_chain() {
        for (chain, expected) in [
            ("Frame", &[1][..]),
            ("Button", &[]),
            ("**/Row", &[3, 4, 5]),
            ("**/Row[2]", &[4]),
            ("**/Row[-1]", &[5]),
            ("**/Row[4]", &[]),
            ("*/*/*[-2]", &[4]),
            ("Frame/**/*", &[2, 3, 4, 5, 6]),
            ("**/Row[`enabled == true`][`text CONTAINS '$'`]", &[5]),
            ("**/*[$text == 'it\\'s $$5'$]", &[1, 2]),
            ("**/*[$text == 'Add'$][`class == 'Frame'`][1]", &[1]),
            ("**/Button/..", &[1]),
            ("**/Row/..", &[2]),
            ("**/Row[1]/^*", &[2, 1]),
            ("**/Row[1]/^*[-1]", &[1]),
            ("**/List/>Button", &[6]),
            ("**/Row[3]/<*[1]", &[4]),
            ("**/Row[2]/~Row", &[3, 5]),
        ] {
            assert_eq!(follow(&screen(), chain, 0, known).unwrap(), expected, "{chain}");
        }
        assert_eq!(follow(&screen(), "Row[1]", 2, known).unwrap(), [3]);
    }
}
