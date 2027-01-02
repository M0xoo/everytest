//! Reads YAML into a tree that knows where everything stood.

use std::{collections::HashMap, iter::Peekable};

use everytest_language::Position;
use everytest_playwright::SyntaxError;
use granit_parser::{BorrowedInput, Event, Marker, Parser, ScalarStyle, ScanError, Span};
use serde_json::Value;

#[derive(Debug, Clone)]
pub struct Node {
    pub at: Position,
    pub kind: Kind,
}

#[derive(Debug, Clone)]
pub enum Kind {
    /// A text, and whether it was written without quotes, so that it can also be a number or nothing at all.
    Scalar(String, bool),
    List(Vec<Node>),
    Map(Vec<(Node, Node)>),
}

impl Node {
    pub fn get(&self, name: &str) -> Option<&Node> {
        let Kind::Map(entries) = &self.kind else { return None };
        let value = entries.iter().find(|(key, _)| key.text() == Some(name)).map(|(_, value)| value)?;
        (!value.is_nothing()).then_some(value)
    }

    pub fn text(&self) -> Option<&str> {
        match &self.kind {
            Kind::Scalar(text, _) if !self.is_nothing() => Some(text),
            _ => None,
        }
    }

    pub fn items(&self) -> &[Node] {
        if let Kind::List(items) = &self.kind { items } else { &[] }
    }

    pub fn entries(&self) -> &[(Node, Node)] {
        if let Kind::Map(entries) = &self.kind { entries } else { &[] }
    }

    pub fn is_nothing(&self) -> bool {
        matches!(&self.kind, Kind::Scalar(text, true) if matches!(text.as_str(), "" | "~" | "null" | "Null" | "NULL"))
    }

    /// The same without places. `fill` changes its texts.
    pub fn value(&self, fill: &dyn Fn(&str) -> String) -> Value {
        match &self.kind {
            Kind::Scalar(text, is_plain) => match text.as_str() {
                _ if self.is_nothing() => Value::Null,
                "true" if *is_plain => true.into(),
                "false" if *is_plain => false.into(),
                number if *is_plain && number.parse::<serde_json::Number>().is_ok() => {
                    number.parse::<serde_json::Number>().map_or(Value::Null, Value::Number)
                }
                text => fill(text).into(),
            },
            Kind::List(items) => items.iter().map(|item| item.value(fill)).collect(),
            Kind::Map(entries) => {
                let entries = entries.iter().filter_map(|(key, value)| Some((key.text()?.to_owned(), value.value(fill))));
                Value::Object(entries.collect())
            }
        }
    }

    pub fn error(&self, message: impl Into<String>) -> SyntaxError {
        SyntaxError { at: self.at, message: message.into() }
    }
}

fn position(marker: &Marker) -> Position {
    let number = |value| u32::try_from(value).unwrap_or(u32::MAX);
    Position { line: number(marker.line()), column: number(marker.col() + 1) }
}

fn broken(error: &ScanError) -> SyntaxError {
    SyntaxError { at: position(error.marker()), message: error.info() }
}

/// The documents of a file.
pub fn read(source: &str) -> Result<Vec<Node>, SyntaxError> {
    let mut events = Parser::new_from_str(source).peekable();
    let mut anchors = HashMap::new();
    let mut documents = Vec::new();
    while let Some(event) = events.next() {
        if let Event::DocumentStart { .. } = event.map_err(|error| broken(&error))?.0 {
            documents.push(node(&mut events, &mut anchors)?);
        }
    }
    Ok(documents)
}

type Events<'i, T> = Peekable<Parser<'i, T>>;

fn next<'i, T: BorrowedInput<'i>>(events: &mut Events<'i, T>) -> Result<(Event<'i>, Span), SyntaxError> {
    loop {
        let event = events.next().transpose().map_err(|error| broken(&error))?;
        match event {
            Some((Event::Comment { .. }, _)) => {}
            Some(event) => return Ok(event),
            None => {
                return Err(SyntaxError { at: Position { line: 1, column: 1 }, message: "the file ends too early".to_owned() });
            }
        }
    }
}

fn node<'i, T: BorrowedInput<'i>>(events: &mut Events<'i, T>, anchors: &mut HashMap<usize, Node>) -> Result<Node, SyntaxError> {
    let first = next(events)?;
    begun(first, events, anchors)
}

fn begun<'i, T: BorrowedInput<'i>>(
    (event, span): (Event<'i>, Span),
    events: &mut Events<'i, T>,
    anchors: &mut HashMap<usize, Node>,
) -> Result<Node, SyntaxError> {
    let at = position(&span.start);
    let (kind, anchor) = match event {
        Event::Scalar { value, style, anchor_id, .. } => {
            (Kind::Scalar(value.into_owned(), matches!(style, ScalarStyle::Plain { .. })), anchor_id)
        }
        Event::SequenceStart { anchor_id, .. } => {
            let mut items = Vec::new();
            loop {
                match next(events)? {
                    (Event::SequenceEnd { .. }, _) => break,
                    event => items.push(begun(event, events, anchors)?),
                }
            }
            (Kind::List(items), anchor_id)
        }
        Event::MappingStart { anchor_id, .. } => {
            let mut entries: Vec<(Node, Node)> = Vec::new();
            loop {
                let key = match next(events)? {
                    (Event::MappingEnd { .. }, _) => break,
                    event => begun(event, events, anchors)?,
                };
                let value = node(events, anchors)?;
                if key.text() == Some("<<") {
                    entries.extend(value.entries().iter().cloned());
                } else {
                    entries.push((key, value));
                }
            }
            (Kind::Map(entries), anchor_id)
        }
        Event::Alias { anchor_id, .. } => match anchors.get(&anchor_id) {
            Some(known) => return Ok(Node { at, kind: known.kind.clone() }),
            None => return Err(SyntaxError { at, message: "this refers to nothing".to_owned() }),
        },
        // A document without anything in it.
        _ => return Ok(Node { at, kind: Kind::Scalar(String::new(), true) }),
    };
    let node = Node { at, kind };
    if anchor != 0 {
        anchors.insert(anchor, node.clone());
    }
    Ok(node)
}
