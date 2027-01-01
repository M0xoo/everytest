//! XPath 1.0 over the tree of an app, with the functions of 2.0 that tests use. There is no text between elements there.

use std::cmp::Ordering;

use crate::{
    failure::{Failure, Result},
    tree::Tree,
};

/// Something a path can lead to. The document itself comes before all of its elements.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Item {
    Document,
    Element(usize),
    Attribute(usize, usize),
}

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Name(String),
    Text(String),
    Number(f64),
    Sign(&'static str),
    /// `and`, `or`, `div`, `mod` or `*` between two values.
    Between(String),
}

const SIGNS: &[&str] =
    &["//", "::", "..", "!=", "<=", ">=", "/", "|", "+", "-", "=", "<", ">", "(", ")", "[", "]", ",", "@", ".", "*", "$"];

fn tokens(path: &str) -> Result<Vec<Token>> {
    let mut found: Vec<Token> = Vec::new();
    let mut rest = path.trim_start();
    while let Some(first) = rest.chars().next() {
        // After a value there can only be something between two of them.
        let is_after_value = match found.last() {
            None | Some(Token::Between(_)) => false,
            Some(Token::Sign(sign)) => matches!(*sign, ")" | "]" | "." | ".." | "*"),
            Some(_) => true,
        };
        let length = if first == '"' || first == '\'' {
            // Two of them stand for one in the text.
            let twice = format!("{first}{first}");
            let mut end = 1;
            loop {
                end += rest[end..].find(first).ok_or_else(|| wrong(path, "a text does not end"))?;
                if !rest[end..].starts_with(&twice) {
                    break;
                }
                end += 2;
            }
            found.push(Token::Text(rest[1..end].replace(&twice, &first.to_string())));
            end + 1
        } else if first.is_ascii_digit() || (first == '.' && rest[1..].starts_with(|next: char| next.is_ascii_digit())) {
            let length = rest.find(|next: char| !next.is_ascii_digit() && next != '.').unwrap_or(rest.len());
            found.push(Token::Number(rest[..length].parse().map_err(|_| wrong(path, "a number cannot be read"))?));
            length
        } else if first.is_alphabetic() || first == '_' {
            let part = |next: char| next.is_alphanumeric() || matches!(next, '_' | '-' | '.');
            let mut length = rest.find(|next: char| !part(next)).unwrap_or(rest.len());
            // `prefix:name`, but not `axis::name`
            if rest[length..].starts_with(':') && !rest[length..].starts_with("::") {
                let name = &rest[length + 1..];
                length += 1 + name.find(|next: char| !part(next) && next != '*').unwrap_or(name.len());
            }
            let name = rest[..length].to_owned();
            found.push(if is_after_value { Token::Between(name) } else { Token::Name(name) });
            length
        } else {
            let sign = SIGNS.iter().find(|sign| rest.starts_with(**sign));
            let sign = sign.ok_or_else(|| wrong(path, &format!("`{first}` has no meaning there")))?;
            found.push(if *sign == "*" && is_after_value { Token::Between("*".to_owned()) } else { Token::Sign(sign) });
            sign.len()
        };
        rest = rest[length..].trim_start();
    }
    Ok(found)
}

fn wrong(path: &str, why: &str) -> Failure {
    Failure::selector(format!("`{path}` is no XPath that can be used: {why}"))
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Axis {
    Ancestor,
    AncestorOrSelf,
    Attribute,
    Child,
    Descendant,
    DescendantOrSelf,
    Following,
    FollowingSibling,
    Parent,
    Preceding,
    PrecedingSibling,
    Itself,
}

#[derive(Debug, Clone, PartialEq)]
enum Test {
    /// `node()`
    Anything,
    /// `*`
    Named,
    Name(String),
    /// `text()` and `comment()`, which are never there.
    Nothing,
}

#[derive(Debug, Clone)]
struct Step {
    axis: Axis,
    test: Test,
    conditions: Vec<Expression>,
}

#[derive(Debug, Clone)]
enum Expression {
    Path { from: Option<Box<Expression>>, is_absolute: bool, steps: Vec<Step> },
    Only { of: Box<Expression>, conditions: Vec<Expression> },
    Between { sign: String, left: Box<Expression>, right: Box<Expression> },
    Negative(Box<Expression>),
    Text(String),
    Number(f64),
    Call { name: String, arguments: Vec<Expression> },
}

/// What stands between two values, from what binds the least.
const LEVELS: &[&[&str]] = &[&["or"], &["and"], &["=", "!="], &["<", "<=", ">", ">="], &["+", "-"], &["*", "div", "mod"]];

struct Reader<'a> {
    path: &'a str,
    tokens: Vec<Token>,
    at: usize,
}

impl Reader<'_> {
    fn next_is(&self, sign: &str) -> bool {
        matches!(self.tokens.get(self.at), Some(Token::Sign(next)) if *next == sign)
    }

    fn take(&mut self, sign: &str) -> bool {
        let is_next = self.next_is(sign);
        self.at += usize::from(is_next);
        is_next
    }

    fn need(&mut self, sign: &str) -> Result<()> {
        if self.take(sign) { Ok(()) } else { Err(wrong(self.path, &format!("a `{sign}` is missing"))) }
    }

    fn expression(&mut self, level: usize) -> Result<Expression> {
        let Some(signs) = LEVELS.get(level) else { return self.negative() };
        let mut left = self.expression(level + 1)?;
        loop {
            let sign = match self.tokens.get(self.at) {
                Some(Token::Sign(sign)) if signs.contains(sign) => (*sign).to_owned(),
                Some(Token::Between(sign)) if signs.contains(&&**sign) => sign.clone(),
                _ => return Ok(left),
            };
            self.at += 1;
            let right = self.expression(level + 1)?;
            left = Expression::Between { sign, left: Box::new(left), right: Box::new(right) };
        }
    }

    fn negative(&mut self) -> Result<Expression> {
        if self.take("-") {
            return Ok(Expression::Negative(Box::new(self.negative()?)));
        }
        let mut left = self.path()?;
        while self.take("|") {
            let right = self.path()?;
            left = Expression::Between { sign: "|".to_owned(), left: Box::new(left), right: Box::new(right) };
        }
        Ok(left)
    }

    fn path(&mut self) -> Result<Expression> {
        let is_value = match self.tokens.get(self.at) {
            Some(Token::Text(_) | Token::Number(_)) => true,
            Some(Token::Sign(sign)) => *sign == "(",
            // These look like functions and are not.
            Some(Token::Name(name)) => {
                matches!(self.tokens.get(self.at + 1), Some(Token::Sign("(")))
                    && !matches!(&**name, "node" | "text" | "comment" | "processing-instruction")
            }
            _ => false,
        };
        let mut steps = Vec::new();
        if is_value {
            let of = self.value()?;
            let conditions = self.conditions()?;
            let from = if conditions.is_empty() { of } else { Expression::Only { of: Box::new(of), conditions } };
            if !self.next_is("/") && !self.next_is("//") {
                return Ok(from);
            }
            self.steps(&mut steps)?;
            return Ok(Expression::Path { from: Some(Box::new(from)), is_absolute: false, steps });
        }
        let is_absolute = self.next_is("/") || self.next_is("//");
        if is_absolute {
            self.steps(&mut steps)?;
        } else {
            steps.push(self.step()?);
            self.steps(&mut steps)?;
        }
        Ok(Expression::Path { from: None, is_absolute, steps })
    }

    fn steps(&mut self, steps: &mut Vec<Step>) -> Result<()> {
        loop {
            if self.take("//") {
                steps.push(Step { axis: Axis::DescendantOrSelf, test: Test::Anything, conditions: Vec::new() });
            } else if !self.take("/") {
                return Ok(());
            } else if steps.is_empty() && !self.is_step() {
                // `/` alone is the document.
                return Ok(());
            }
            steps.push(self.step()?);
        }
    }

    fn is_step(&self) -> bool {
        match self.tokens.get(self.at) {
            Some(Token::Name(_)) => true,
            Some(Token::Sign(sign)) => matches!(*sign, "@" | "." | ".." | "*"),
            _ => false,
        }
    }

    fn step(&mut self) -> Result<Step> {
        for (sign, axis) in [("..", Axis::Parent), (".", Axis::Itself)] {
            if self.take(sign) {
                return Ok(Step { axis, test: Test::Anything, conditions: self.conditions()? });
            }
        }
        let mut axis = if self.take("@") { Axis::Attribute } else { Axis::Child };
        if let (Some(Token::Name(name)), Some(Token::Sign("::"))) = (self.tokens.get(self.at), self.tokens.get(self.at + 1)) {
            axis = match &**name {
                "ancestor" => Axis::Ancestor,
                "ancestor-or-self" => Axis::AncestorOrSelf,
                "attribute" => Axis::Attribute,
                "child" => Axis::Child,
                "descendant" => Axis::Descendant,
                "descendant-or-self" => Axis::DescendantOrSelf,
                "following" => Axis::Following,
                "following-sibling" => Axis::FollowingSibling,
                "parent" => Axis::Parent,
                "preceding" => Axis::Preceding,
                "preceding-sibling" => Axis::PrecedingSibling,
                "self" => Axis::Itself,
                other => return Err(wrong(self.path, &format!("there is no axis `{other}`"))),
            };
            self.at += 2;
        }
        let test = match self.tokens.get(self.at) {
            Some(Token::Sign("*")) => Test::Named,
            Some(Token::Name(name)) => Test::Name(name.clone()),
            _ => return Err(wrong(self.path, "the name of an element is missing")),
        };
        self.at += 1;
        let test = match test {
            Test::Name(name) if self.take("(") => {
                self.need(")")?;
                if name == "node" { Test::Anything } else { Test::Nothing }
            }
            test => test,
        };
        Ok(Step { axis, test, conditions: self.conditions()? })
    }

    fn conditions(&mut self) -> Result<Vec<Expression>> {
        let mut found = Vec::new();
        while self.take("[") {
            found.push(self.expression(0)?);
            self.need("]")?;
        }
        Ok(found)
    }

    fn value(&mut self) -> Result<Expression> {
        let token = self.tokens.get(self.at).cloned();
        self.at += 1;
        match token {
            Some(Token::Text(text)) => Ok(Expression::Text(text)),
            Some(Token::Number(number)) => Ok(Expression::Number(number)),
            Some(Token::Name(name)) => {
                self.need("(")?;
                let mut arguments = Vec::new();
                while !self.take(")") {
                    if !arguments.is_empty() {
                        self.need(",")?;
                    }
                    arguments.push(self.expression(0)?);
                }
                Ok(Expression::Call { name: name.strip_prefix("fn:").unwrap_or(&name).to_owned(), arguments })
            }
            _ => {
                let inner = self.expression(0)?;
                self.need(")")?;
                Ok(inner)
            }
        }
    }
}

#[derive(Debug, Clone)]
enum Found {
    Items(Vec<Item>),
    Text(String),
    Number(f64),
    Bool(bool),
}

struct Here {
    item: Item,
    position: usize,
    count: usize,
}

struct Search<'t> {
    tree: &'t Tree,
    path: &'t str,
    only_first: bool,
}

fn number(text: &str) -> f64 {
    text.trim().parse().unwrap_or(f64::NAN)
}

fn spelled(number: f64) -> String {
    match number {
        _ if number.is_nan() => "NaN".to_owned(),
        _ if number.is_infinite() => if number > 0.0 { "Infinity" } else { "-Infinity" }.to_owned(),
        _ => number.to_string(),
    }
}

impl Search<'_> {
    fn text_of(&self, item: Item) -> String {
        match item {
            Item::Attribute(node, at) => self.tree.nodes[node].attributes[at].1.clone(),
            _ => String::new(),
        }
    }

    fn name_of(&self, item: Item) -> String {
        match item {
            Item::Document => String::new(),
            Item::Element(node) => self.tree.nodes[node].name.clone(),
            Item::Attribute(node, at) => self.tree.nodes[node].attributes[at].0.to_owned(),
        }
    }

    fn text(&self, found: &Found) -> String {
        match found {
            Found::Items(items) => items.first().map(|item| self.text_of(*item)).unwrap_or_default(),
            Found::Text(text) => text.clone(),
            Found::Number(number) => spelled(*number),
            Found::Bool(is) => is.to_string(),
        }
    }

    fn number(&self, found: &Found) -> f64 {
        match found {
            Found::Number(number) => *number,
            Found::Bool(is) => f64::from(u8::from(*is)),
            other => number(&self.text(other)),
        }
    }

    fn is_true(found: &Found) -> bool {
        match found {
            Found::Items(items) => !items.is_empty(),
            Found::Text(text) => !text.is_empty(),
            Found::Number(number) => *number != 0.0 && !number.is_nan(),
            Found::Bool(is) => *is,
        }
    }

    /// What is on an axis, the nearest first.
    fn along(&self, axis: Axis, item: Item) -> Vec<Item> {
        let count = self.tree.nodes.len();
        let all = |range: std::ops::Range<usize>| range.map(Item::Element).collect::<Vec<_>>();
        let parent = |item: Item| match item {
            Item::Document => None,
            Item::Element(node) => Some(self.tree.nodes[node].parent.map_or(Item::Document, Item::Element)),
            Item::Attribute(node, _) => Some(Item::Element(node)),
        };
        let siblings = |node: usize| match self.tree.nodes[node].parent {
            Some(parent) => self.tree.children(parent).collect(),
            None => vec![node],
        };
        match (axis, item) {
            (Axis::Itself, _) => vec![item],
            (Axis::Parent, _) => parent(item).into_iter().collect(),
            (Axis::Ancestor, _) => std::iter::successors(parent(item), |item| parent(*item)).collect(),
            (Axis::AncestorOrSelf, _) => std::iter::successors(Some(item), |item| parent(*item)).collect(),
            (Axis::Attribute, Item::Element(node)) => {
                (0..self.tree.nodes[node].attributes.len()).map(|at| Item::Attribute(node, at)).collect()
            }
            (Axis::Child, Item::Document) => all(0..count.min(1)),
            (Axis::Child, Item::Element(node)) => self.tree.children(node).map(Item::Element).collect(),
            (Axis::Descendant, Item::Document) => all(0..count),
            (Axis::Descendant, Item::Element(node)) => all(node + 1..self.tree.nodes[node].end),
            (Axis::DescendantOrSelf, Item::Document) => std::iter::once(item).chain(all(0..count)).collect(),
            (Axis::DescendantOrSelf, Item::Element(node)) => all(node..self.tree.nodes[node].end),
            (Axis::DescendantOrSelf, Item::Attribute(..)) => vec![item],
            (Axis::Following, Item::Element(node)) => all(self.tree.nodes[node].end..count),
            (Axis::Preceding, Item::Element(node)) => {
                let is_beside = |other: &usize| self.tree.nodes[*other].end <= node;
                (0..node).rev().filter(is_beside).map(Item::Element).collect()
            }
            (Axis::FollowingSibling, Item::Element(node)) => {
                siblings(node).into_iter().filter(|other| *other > node).map(Item::Element).collect()
            }
            (Axis::PrecedingSibling, Item::Element(node)) => {
                siblings(node).into_iter().rev().filter(|other| *other < node).map(Item::Element).collect()
            }
            _ => Vec::new(),
        }
    }

    fn fits(&self, test: &Test, item: Item) -> bool {
        match test {
            Test::Anything => true,
            Test::Named => item != Item::Document,
            Test::Name(name) => item != Item::Document && self.name_of(item) == *name,
            Test::Nothing => false,
        }
    }

    fn filter(&self, mut items: Vec<Item>, conditions: &[Expression]) -> Result<Vec<Item>> {
        for condition in conditions {
            let count = items.len();
            let mut kept = Vec::new();
            for (index, item) in items.into_iter().enumerate() {
                let position = index + 1;
                let is_kept = match self.evaluate(condition, &Here { item, position, count })? {
                    Found::Number(number) => number == position as f64,
                    found => Self::is_true(&found),
                };
                if is_kept {
                    kept.push(item);
                }
            }
            items = kept;
        }
        Ok(items)
    }

    fn walk(&self, mut items: Vec<Item>, steps: &[Step]) -> Result<Vec<Item>> {
        for step in steps {
            let mut next = Vec::new();
            for item in items {
                let mut along = self.along(step.axis, item);
                along.retain(|item| self.fits(&step.test, *item));
                next.extend(self.filter(along, &step.conditions)?);
            }
            next.sort_unstable();
            next.dedup();
            items = next;
        }
        Ok(items)
    }

    fn items(&self, expression: &Expression, here: &Here) -> Result<Vec<Item>> {
        match self.evaluate(expression, here)? {
            Found::Items(items) => Ok(items),
            _ => Err(wrong(self.path, "elements were expected, and there is a value")),
        }
    }

    fn compare(&self, sign: &str, left: &Found, right: &Found) -> bool {
        if let Found::Items(items) = left
            && !matches!(right, Found::Bool(_))
        {
            return items.iter().any(|item| self.compare(sign, &Found::Text(self.text_of(*item)), right));
        }
        if let Found::Items(items) = right
            && !matches!(left, Found::Bool(_))
        {
            return items.iter().any(|item| self.compare(sign, left, &Found::Text(self.text_of(*item))));
        }
        let is_equality = matches!(sign, "=" | "!=");
        if is_equality && (matches!(left, Found::Bool(_)) || matches!(right, Found::Bool(_))) {
            return (Self::is_true(left) == Self::is_true(right)) == (sign == "=");
        }
        if is_equality && matches!((left, right), (Found::Text(_), Found::Text(_))) {
            return (self.text(left) == self.text(right)) == (sign == "=");
        }
        let order = self.number(left).partial_cmp(&self.number(right));
        match sign {
            "=" => order == Some(Ordering::Equal),
            "!=" => order != Some(Ordering::Equal),
            "<" => order == Some(Ordering::Less),
            "<=" => matches!(order, Some(Ordering::Less | Ordering::Equal)),
            ">" => order == Some(Ordering::Greater),
            _ => matches!(order, Some(Ordering::Greater | Ordering::Equal)),
        }
    }

    fn evaluate(&self, expression: &Expression, here: &Here) -> Result<Found> {
        Ok(match expression {
            Expression::Text(text) => Found::Text(text.clone()),
            Expression::Number(number) => Found::Number(*number),
            Expression::Negative(of) => Found::Number(-self.number(&self.evaluate(of, here)?)),
            Expression::Path { from, is_absolute, steps } => {
                let begin = match from {
                    Some(from) => self.items(from, here)?,
                    None if *is_absolute => vec![Item::Document],
                    None => vec![here.item],
                };
                Found::Items(self.walk(begin, steps)?)
            }
            Expression::Only { of, conditions } => Found::Items(self.filter(self.items(of, here)?, conditions)?),
            Expression::Between { sign, left, right } => match &**sign {
                "or" => Found::Bool(Self::is_true(&self.evaluate(left, here)?) || Self::is_true(&self.evaluate(right, here)?)),
                "and" => Found::Bool(Self::is_true(&self.evaluate(left, here)?) && Self::is_true(&self.evaluate(right, here)?)),
                "|" => {
                    let mut items = self.items(left, here)?;
                    items.extend(self.items(right, here)?);
                    items.sort_unstable();
                    items.dedup();
                    Found::Items(items)
                }
                "=" | "!=" | "<" | "<=" | ">" | ">=" => {
                    Found::Bool(self.compare(sign, &self.evaluate(left, here)?, &self.evaluate(right, here)?))
                }
                _ => {
                    let (left, right) = (self.number(&self.evaluate(left, here)?), self.number(&self.evaluate(right, here)?));
                    Found::Number(match &**sign {
                        "+" => left + right,
                        "-" => left - right,
                        "*" => left * right,
                        "div" => left / right,
                        _ => left % right,
                    })
                }
            },
            Expression::Call { name, arguments } => self.call(name, arguments, here)?,
        })
    }

    fn call(&self, name: &str, arguments: &[Expression], here: &Here) -> Result<Found> {
        if self.only_first && matches!(name, "ends-with" | "matches" | "replace" | "lower-case" | "upper-case" | "abs") {
            return Err(wrong(self.path, &format!("`{name}()` is not in XPath 1, and the setting `enforceXPath1` is on")));
        }
        // Appium refuses it as well: the text of an element is its attribute.
        let is_text = |argument: &Expression| match argument {
            Expression::Path { steps, .. } => steps.last().is_some_and(|step| step.test == Test::Nothing),
            _ => false,
        };
        let takes_texts = matches!(
            name,
            "contains"
                | "starts-with"
                | "ends-with"
                | "matches"
                | "replace"
                | "lower-case"
                | "upper-case"
                | "string-length"
                | "normalize-space"
                | "substring"
                | "substring-before"
                | "substring-after"
                | "translate"
        );
        if takes_texts && !self.only_first && arguments.iter().any(is_text) {
            return Err(wrong(self.path, &format!("`{name}()` cannot use `text()`; the text is in `@text`")));
        }
        let given = arguments.iter().map(|argument| self.evaluate(argument, here)).collect::<Result<Vec<_>>>()?;
        let takes = |least: usize, most: usize| {
            let fits = (least..=most).contains(&given.len());
            if fits { Ok(()) } else { Err(wrong(self.path, &format!("`{name}()` has {} arguments", given.len()))) }
        };
        let itself = Found::Items(vec![here.item]);
        let first = given.first().unwrap_or(&itself);
        let text = |index: usize| given.get(index).map(|found| self.text(found)).unwrap_or_default();
        let regex = |index: usize, flags: usize| {
            let regex = regress::Regex::with_flags(&text(index), text(flags).as_str());
            regex.map_err(|error| wrong(self.path, &format!("the regular expression cannot be read: {error}")))
        };
        Ok(match name {
            "last" => takes(0, 0).map(|()| Found::Number(here.count as f64))?,
            "position" => takes(0, 0).map(|()| Found::Number(here.position as f64))?,
            "count" => {
                takes(1, 1)?;
                match first {
                    Found::Items(items) => Found::Number(items.len() as f64),
                    _ => return Err(wrong(self.path, "`count()` needs elements")),
                }
            }
            "exists" | "empty" => {
                takes(1, 1)?;
                let is_empty = matches!(first, Found::Items(items) if items.is_empty());
                Found::Bool(is_empty == (name == "empty"))
            }
            "name" | "local-name" => {
                takes(0, 1)?;
                match first {
                    Found::Items(items) => Found::Text(items.first().map(|item| self.name_of(*item)).unwrap_or_default()),
                    _ => return Err(wrong(self.path, &format!("`{name}()` needs an element"))),
                }
            }
            "string" => takes(0, 1).map(|()| Found::Text(self.text(first)))?,
            "number" => takes(0, 1).map(|()| Found::Number(self.number(first)))?,
            "boolean" => takes(1, 1).map(|()| Found::Bool(Self::is_true(first)))?,
            "not" => takes(1, 1).map(|()| Found::Bool(!Self::is_true(first)))?,
            "true" | "false" => takes(0, 0).map(|()| Found::Bool(name == "true"))?,
            "concat" => takes(2, usize::MAX).map(|()| Found::Text((0..given.len()).map(text).collect()))?,
            "contains" => takes(2, 2).map(|()| Found::Bool(text(0).contains(&text(1))))?,
            "starts-with" => takes(2, 2).map(|()| Found::Bool(text(0).starts_with(&text(1))))?,
            "ends-with" => takes(2, 2).map(|()| Found::Bool(text(0).ends_with(&text(1))))?,
            "matches" => {
                takes(2, 3)?;
                Found::Bool(regex(1, 2)?.find(&text(0)).is_some())
            }
            "replace" => {
                takes(3, 4)?;
                Found::Text(regex(1, 3)?.replace_all(&text(0), &text(2)))
            }
            "lower-case" => takes(1, 1).map(|()| Found::Text(text(0).to_lowercase()))?,
            "upper-case" => takes(1, 1).map(|()| Found::Text(text(0).to_uppercase()))?,
            "string-length" => takes(0, 1).map(|()| Found::Number(self.text(first).chars().count() as f64))?,
            "normalize-space" => {
                takes(0, 1)?;
                Found::Text(self.text(first).split_whitespace().collect::<Vec<_>>().join(" "))
            }
            "substring-before" | "substring-after" => {
                takes(2, 2)?;
                let (whole, part) = (text(0), text(1));
                let parts = whole.split_once(&*part).unwrap_or_default();
                Found::Text(if name == "substring-before" { parts.0 } else { parts.1 }.to_owned())
            }
            "substring" => {
                takes(2, 3)?;
                let start = self.number(&given[1]).round();
                let end = given.get(2).map_or(f64::INFINITY, |length| start + self.number(length).round());
                let is_in = |index: usize| (index + 1) as f64 >= start && ((index + 1) as f64) < end;
                Found::Text(text(0).chars().enumerate().filter(|(index, _)| is_in(*index)).map(|(_, next)| next).collect())
            }
            "translate" => {
                takes(3, 3)?;
                let (from, to): (Vec<_>, Vec<_>) = (text(1).chars().collect(), text(2).chars().collect());
                let other = |next: char| match from.iter().position(|known| *known == next) {
                    Some(at) => to.get(at).copied(),
                    None => Some(next),
                };
                Found::Text(text(0).chars().filter_map(other).collect())
            }
            "sum" => match first {
                Found::Items(items) => Found::Number(items.iter().map(|item| number(&self.text_of(*item))).sum()),
                _ => return Err(wrong(self.path, "`sum()` needs elements")),
            },
            "floor" => takes(1, 1).map(|()| Found::Number(self.number(first).floor()))?,
            "ceiling" => takes(1, 1).map(|()| Found::Number(self.number(first).ceil()))?,
            "round" => takes(1, 1).map(|()| Found::Number((self.number(first) + 0.5).floor()))?,
            "abs" => takes(1, 1).map(|()| Found::Number(self.number(first).abs()))?,
            other => return Err(wrong(self.path, &format!("there is no function `{other}()`"))),
        })
    }
}

/// The elements a path leads to, in the order of the document. A relative one begins at `from`, or at the document.
/// `only_first` leaves out what came with the second version of XPath.
pub fn find(tree: &Tree, path: &str, from: Option<usize>, only_first: bool) -> Result<Vec<usize>> {
    let mut reader = Reader { path, tokens: tokens(path)?, at: 0 };
    let expression = reader.expression(0)?;
    if reader.at < reader.tokens.len() {
        return Err(wrong(path, "it goes on after its end"));
    }
    let here = Here { item: from.map_or(Item::Document, Item::Element), position: 1, count: 1 };
    let items = Search { tree, path, only_first }.items(&expression, &here)?;
    let element = |item: Item| match item {
        Item::Element(node) => Some(Ok(node)),
        Item::Document => None,
        Item::Attribute(..) => Some(Err(wrong(path, "it leads to an attribute, and not to an element"))),
    };
    items.into_iter().filter_map(element).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tree::tests::tree;

    fn app() -> Tree {
        tree(&[
            (0, "hierarchy", &[]),
            (1, "android.widget.FrameLayout", &[("index", "0")]),
            (2, "android.widget.TextView", &[("text", "Title"), ("resource-id", "app:id/title")]),
            (2, "android.view.ViewGroup", &[("index", "1")]),
            (3, "android.widget.TextView", &[("text", "Milk"), ("checked", "false")]),
            (3, "android.widget.Button", &[("text", "Remove"), ("content-desc", "Remove Milk")]),
            (2, "android.view.ViewGroup", &[("index", "2")]),
            (3, "android.widget.TextView", &[("text", " Rye  bread ")]),
            (3, "android.widget.Button", &[("text", "Remove"), ("content-desc", "Remove Rye bread")]),
        ])
    }

    fn found(path: &str) -> Vec<usize> {
        find(&app(), path, None, false).unwrap()
    }

    #[test]
    fn follows_paths() {
        assert_eq!(found("/hierarchy/android.widget.FrameLayout/android.widget.TextView"), [2]);
        assert_eq!(found("//android.widget.Button"), [5, 8]);
        assert_eq!(found("//android.widget.Button[1]"), [5, 8]);
        assert_eq!(found("(//android.widget.Button)[last()]"), [8]);
        assert_eq!(found("//android.view.ViewGroup[2]/android.widget.Button"), [8]);
        assert_eq!(found("//*[@text='Milk']/following-sibling::android.widget.Button"), [5]);
        assert_eq!(found("//android.widget.Button[@text='Remove']/preceding-sibling::*[1]"), [4, 7]);
        assert_eq!(found("//*[@text='Milk']/.."), [3]);
        assert_eq!(found("//*[@text='Milk']/ancestor::*"), [0, 1, 3]);
        assert_eq!(found("//*[@text='Milk']/ancestor::*[1]"), [3]);
        assert_eq!(found("//*[@text='Milk']/following::android.widget.TextView"), [7]);
        assert_eq!(found("//*[@text='Milk']/preceding::*"), [2]);
        assert_eq!(found("//android.widget.TextView[@text='Title'] | //*[@checked]"), [2, 4]);
        assert_eq!(found("//*[.//*[@text='Milk']][last()]"), [0, 1, 3]);
        assert_eq!(find(&app(), ".//android.widget.Button", Some(6), false).unwrap(), [8]);
        assert_eq!(find(&app(), "//android.widget.Button", Some(6), false).unwrap(), [5, 8]);
    }

    #[test]
    fn judges_conditions() {
        assert_eq!(found("//*[contains(@content-desc, 'Milk') and @text=\"Remove\"]"), [5]);
        assert_eq!(found("//*[starts-with(@resource-id, 'app:') or @index=2]"), [2, 6]);
        assert_eq!(found("//*[not(@text) and @index > 0]"), [3, 6]);
        assert_eq!(found("//*[normalize-space(@text)='Rye bread']"), [7]);
        assert_eq!(found("//android.widget.TextView[position() mod 2 = 1 and @text != 'Milk']"), [2, 7]);
        assert_eq!(found("//*[count(*) = 2]"), [3, 6]);
        assert_eq!(found("//*[translate(@text, 'MILK', 'milk')='milk']"), [4]);
        assert_eq!(found("//*[lower-case(@text)='milk' or matches(@text, '^T.*e$')]"), [2, 4]);
        assert_eq!(found("//*[string-length(@text) = 5]"), [2]);
        assert_eq!(found("//*[substring(@text, 2, 3) = 'itl' or ends-with(@content-desc, 'bread')]"), [2, 8]);
        assert_eq!(found("//*[name()='android.widget.Button' and @text]"), [5, 8]);
        assert_eq!(found("//*[text()='Milk']"), [0usize; 0]);
        assert_eq!(found("//*[@text='it''s']"), [0usize; 0]);
    }

    #[test]
    fn says_what_is_wrong() {
        for path in [
            "//*[contains(text(), 'Milk')]",
            "//*[normalize-space(text())='Milk']",
            "//*[@text='a]",
            "//*[",
            "//*[@text=='a']",
            "//[@text]",
            "//*[nothing(@a)]",
            "count(//*)",
            "//a//",
            "//*/@text",
            "",
        ] {
            assert_eq!(find(&app(), path, None, false).unwrap_err().kind, crate::failure::Kind::InvalidSelector, "{path}");
        }
    }

    #[test]
    fn keeps_to_the_first_version() {
        let path = "//*[matches(@text, 'M.lk')]";
        assert_eq!(find(&app(), path, None, false).unwrap(), [4]);
        assert_eq!(find(&app(), path, None, true).unwrap_err().kind, crate::failure::Kind::InvalidSelector);
        assert!(find(&app(), "//*[contains(text(), 'Milk')]", None, true).is_ok());
    }
}
