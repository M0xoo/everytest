//! What JavaScript itself brings along: methods of texts and lists, and global names.

use std::{
    cell::RefCell,
    cmp::Ordering,
    rc::Rc,
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use everytest_language::Name;

use super::{
    World,
    bridge::only_local,
    interpret::{call, call_and_wait},
    journal::{Kind, draw},
    value::{Fields, Flow, Host, Local, Native, Promise, Regex, Stop, Thrown, Value},
    web::{Address, Query},
};

/// Every method below, for telling whether a file can run before it does.
pub const METHODS: &[&str] = &[
    "abs",
    "add",
    "assign",
    "at",
    "catch",
    "ceil",
    "charAt",
    "charCodeAt",
    "clear",
    "concat",
    "delete",
    "endsWith",
    "entries",
    "error",
    "every",
    "exec",
    "fill",
    "filter",
    "finally",
    "find",
    "findIndex",
    "findLast",
    "flat",
    "flatMap",
    "floor",
    "forEach",
    "from",
    "fromEntries",
    "get",
    "getTime",
    "has",
    "hasOwnProperty",
    "includes",
    "indexOf",
    "info",
    "isArray",
    "isFinite",
    "isInteger",
    "isNaN",
    "join",
    "keys",
    "lastIndexOf",
    "localeCompare",
    "log",
    "map",
    "match",
    "matchAll",
    "max",
    "min",
    "now",
    "padEnd",
    "padStart",
    "parse",
    "pop",
    "pow",
    "push",
    "random",
    "reduce",
    "reject",
    "repeat",
    "replace",
    "replaceAll",
    "resolve",
    "reverse",
    "round",
    "set",
    "shift",
    "slice",
    "some",
    "sort",
    "splice",
    "split",
    "sqrt",
    "startsWith",
    "stringify",
    "substring",
    "test",
    "then",
    "toFixed",
    "toISOString",
    "toLocaleLowerCase",
    "toLocaleUpperCase",
    "toLowerCase",
    "toString",
    "toUpperCase",
    "trim",
    "trimEnd",
    "trimStart",
    "trunc",
    "unshift",
    "valueOf",
    "values",
    "warn",
    "alloc",
    "append",
    "byteLength",
    "equals",
    "getAll",
    "isBuffer",
    "subarray",
];

pub fn regex(source: Name, flags: Name) -> Flow<Value> {
    let compiled = Regex::new(Arc::clone(&source), Arc::clone(&flags));
    let compiled = compiled
        .map_err(|error| Stop::named("SyntaxError", format!("Invalid regular expression: /{source}/{flags}: {error}")))?;
    Ok(Value::Regex(Rc::new(compiled)))
}

/// A place in a list.
#[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "checked to be whole and not negative")]
pub fn index(key: &Value) -> Option<usize> {
    let number = match key {
        Value::Number(number) => *number,
        Value::Text(text) if text.starts_with(|first: char| first.is_ascii_digit()) => text.parse().ok()?,
        _ => return None,
    };
    (number.fract() == 0.0 && (0.0..1e9).contains(&number)).then_some(number as usize)
}

pub fn to_number(value: &Value) -> f64 {
    match value.as_host::<Date>() {
        Some(date) => date.0,
        None => value.to_number(),
    }
}

/// The milliseconds of a date.
pub fn time_of(value: &Value) -> Option<f64> {
    value.as_host::<Date>().map(|date| date.0)
}

/// What a `Set` or a `Map` holds.
pub fn items_of(value: &Value) -> Option<(&'static str, Vec<Value>)> {
    value.as_host::<Collection>().map(|all| (if all.is_map { "map" } else { "set" }, all.items()))
}

pub fn to_text(value: &Value) -> String {
    value.to_text()
}

/// What a loop over `value` or a spread of it goes through.
pub fn iterate(value: &Value) -> Flow<Vec<Value>> {
    match value {
        Value::List(list) => Ok(list.borrow().clone()),
        Value::Text(text) => Ok(text.chars().map(|character| character.to_string().into()).collect()),
        Value::Host(_) => match value.as_host::<Collection>() {
            Some(collection) => Ok(collection.items()),
            None => Err(Stop::type_error(format!("{} is not iterable", value.show()))),
        },
        other if let Some(query) = other.as_host::<Query>() => Ok(query.items()),
        other if super::bridge::holds_remote(other) => Err(Stop::gap("going through something that lives in Node")),
        other => Err(Stop::type_error(format!("{} is not iterable", other.show()))),
    }
}

pub fn member(object: &Value, name: &str) -> Flow<Value> {
    Ok(match (object, name) {
        (Value::Text(text), "length") => text.encode_utf16().count().into(),
        (Value::Text(text), _) => match index(&name.into()) {
            Some(at) => text.chars().nth(at).map_or(Value::Undefined, |character| character.to_string().into()),
            None => Value::Undefined,
        },
        (Value::List(list), "length") => list.borrow().len().into(),
        (Value::Regex(regex), "source") => Value::Text(Arc::clone(&regex.source)),
        (Value::Regex(regex), "flags") => Value::Text(Arc::clone(&regex.flags)),
        (Value::Error(error), "message") => error.message.as_str().into(),
        (Value::Error(error), "name") => Value::Text(Arc::clone(&error.name)),
        (Value::Error(_), "stack") => object.to_text().into(),
        (Value::Class(class), "name") => Value::Text(Arc::clone(&class.class.name)),
        (Value::Class(class), _) => {
            let mut class = Some(class);
            while let Some(here) = class {
                if let Some(value) = here.statics.fields.borrow().get(name) {
                    return Ok(value.clone());
                }
                class = here.parent.as_ref();
            }
            Value::Undefined
        }
        (Value::Native(native), _) => native.members.get(name).cloned().unwrap_or_default(),
        _ => Value::Undefined,
    })
}

fn argument(arguments: &[Value], at: usize) -> Value {
    arguments.get(at).cloned().unwrap_or_default()
}

/// A position counted from the start, or from the end if it is negative.
#[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, clippy::cast_precision_loss, reason = "clamped to the length")]
pub fn position(value: &Value, length: usize, missing: usize) -> usize {
    if matches!(value, Value::Undefined) {
        return missing;
    }
    let number = to_number(value).trunc();
    let from_start = if number < 0.0 { number + length as f64 } else { number };
    if from_start.is_nan() { 0 } else { from_start.clamp(0.0, length as f64) as usize }
}

pub async fn call_method(world: &Rc<World>, object: &Value, name: &str, arguments: Vec<Value>) -> Flow<Value> {
    let found = match object {
        Value::Text(text) => text_method(world, text, name, &arguments).await?,
        Value::List(list) => list_method(world, object, list, name, &arguments).await?,
        Value::Promise(promise) => return promise_method(world, promise, name, arguments).await,
        Value::Regex(regex) => match name {
            "test" => Some(regex.matches(&to_text(&argument(&arguments, 0))).into()),
            "exec" => Some(first_match(regex, &to_text(&argument(&arguments, 0)))),
            _ => None,
        },
        Value::Number(number) => match name {
            "toFixed" => Some(format!("{number:.*}", index(&argument(&arguments, 0)).unwrap_or(0)).into()),
            "toString" if arguments.is_empty() => Some(object.to_text().into()),
            _ => None,
        },
        Value::Object(fields) if name == "hasOwnProperty" => {
            Some(fields.fields.borrow().contains_key(&*to_text(&argument(&arguments, 0))).into())
        }
        _ => None,
    };
    match (found, name) {
        (Some(value), _) => Ok(value),
        (None, "toString") => Ok(object.to_text().into()),
        (None, "valueOf") => Ok(object.clone()),
        (None, _) => Err(Stop::gap(format_args!("{name}() of a {}", object.type_name()))),
    }
}

fn first_match(regex: &Regex, text: &str) -> Value {
    match regex.compiled().find(text) {
        Some(found) => Value::list(
            (0..=found.captures.len())
                .map(|group| found.group(group).and_then(|range| text.get(range)).map_or(Value::Undefined, Value::from)),
        ),
        None => Value::Null,
    }
}

async fn text_method(world: &Rc<World>, text: &str, name: &str, arguments: &[Value]) -> Flow<Option<Value>> {
    let first = argument(arguments, 0);
    let slice =
        |from: usize, to: usize| -> Value { text.chars().skip(from).take(to.saturating_sub(from)).collect::<String>().into() };
    let length = || text.chars().count();
    let place =
        |found: Option<usize>| -> Value { found.map_or(Value::Number(-1.0), |at| text[..at].encode_utf16().count().into()) };
    Ok(Some(match name {
        "includes" => text.contains(&to_text(&first)).into(),
        "startsWith" => text.starts_with(&to_text(&first)).into(),
        "endsWith" => text.ends_with(&to_text(&first)).into(),
        "indexOf" => place(text.find(&to_text(&first))),
        "lastIndexOf" => place(text.rfind(&to_text(&first))),
        "toLowerCase" | "toLocaleLowerCase" => text.to_lowercase().into(),
        "toUpperCase" | "toLocaleUpperCase" => text.to_uppercase().into(),
        "trim" => text.trim().into(),
        "trimStart" => text.trim_start().into(),
        "trimEnd" => text.trim_end().into(),
        "repeat" => text.repeat(index(&first).unwrap_or(0)).into(),
        "concat" => arguments.iter().fold(text.to_owned(), |whole, more| whole + &to_text(more)).into(),
        "at" => {
            let characters: Vec<char> = text.chars().collect();
            let at = position(&first, characters.len(), 0);
            characters.get(at).map_or(Value::Undefined, |character| character.to_string().into())
        }
        "charAt" => text.chars().nth(index(&first).unwrap_or(0)).map(String::from).unwrap_or_default().into(),
        "charCodeAt" => text.encode_utf16().nth(index(&first).unwrap_or(0)).map_or(f64::NAN, f64::from).into(),
        "slice" => slice(position(&first, length(), 0), position(&argument(arguments, 1), length(), length())),
        "substring" => {
            let bound = |value: Value, missing| position(&to_number(&value).max(0.0).into(), length(), missing);
            let from = if matches!(first, Value::Undefined) { 0 } else { bound(first, 0) };
            let to = if arguments.len() > 1 { bound(argument(arguments, 1), length()) } else { length() };
            slice(from.min(to), from.max(to))
        }
        "padStart" | "padEnd" => {
            let missing = index(&first).unwrap_or(0).saturating_sub(length());
            let filler = if arguments.len() > 1 { to_text(&argument(arguments, 1)) } else { " ".to_owned() };
            let padding: String = filler.chars().cycle().take(missing).collect();
            if name == "padStart" { padding + text } else { text.to_owned() + &padding }.into()
        }
        "split" => {
            let parts: Vec<Value> = match &first {
                Value::Undefined => vec![text.into()],
                Value::Regex(regex) => {
                    let mut parts = Vec::new();
                    let mut from = 0;
                    for found in regex.compiled().find_iter(text) {
                        parts.push(text[from..found.start()].into());
                        from = found.end();
                    }
                    parts.push(text[from..].into());
                    parts
                }
                other if to_text(other).is_empty() => text.chars().map(|character| character.to_string().into()).collect(),
                other => text.split(&to_text(other)).map(Value::from).collect(),
            };
            Value::list(parts.into_iter().take(index(&argument(arguments, 1)).unwrap_or(usize::MAX)))
        }
        "match" => {
            let Value::Regex(regex) = &first else { return Err(Stop::gap("match() without a regular expression")) };
            if !regex.is_global() {
                first_match(regex, text)
            } else {
                let all: Vec<Value> = regex.compiled().find_iter(text).map(|found| found.as_str(text).into()).collect();
                if all.is_empty() { Value::Null } else { Value::list(all) }
            }
        }
        "matchAll" => {
            let Value::Regex(regex) = &first else { return Err(Stop::gap("matchAll() without a regular expression")) };
            Value::list(regex.compiled().find_iter(text).map(|found| {
                Value::list(
                    (0..=found.captures.len())
                        .map(|group| found.group(group).and_then(|range| text.get(range)).map_or(Value::Undefined, Value::from)),
                )
            }))
        }
        "replace" | "replaceAll" => replace(world, text, &first, &argument(arguments, 1), name == "replaceAll").await?.into(),
        "localeCompare" => {
            order(text.to_lowercase().cmp(&to_text(&first).to_lowercase()).then_with(|| text.cmp(&to_text(&first))))
        }
        _ => return Ok(None),
    }))
}

fn order(ordering: Ordering) -> Value {
    f64::from(ordering as i8).into()
}

async fn replace(world: &Rc<World>, text: &str, what: &Value, with: &Value, all: bool) -> Flow<String> {
    // What was found: its whole range, and the texts of its groups.
    type Found = (std::ops::Range<usize>, Vec<Value>);
    let found: Vec<Found> = if let Value::Regex(regex) = what {
        let every = regex.compiled().find_iter(text).map(|found| {
            let groups = 1..=found.captures.len();
            let groups =
                groups.map(|group| found.group(group).and_then(|range| text.get(range)).map_or(Value::Undefined, Value::from));
            (found.range(), groups.collect())
        });
        every.take(if regex.is_global() { usize::MAX } else { 1 }).collect()
    } else {
        let what = to_text(what);
        text.match_indices(&what)
            .take(if all { usize::MAX } else { 1 })
            .map(|(at, _)| (at..at + what.len(), Vec::new()))
            .collect()
    };
    let mut out = String::new();
    let mut from = 0;
    for (range, groups) in found {
        out.push_str(&text[from..range.start]);
        from = range.end;
        let whole = &text[range];
        if with.is_function() {
            let mut arguments = vec![whole.into()];
            arguments.extend(groups);
            out.push_str(&to_text(&call_and_wait(world, with, arguments).await?));
        } else {
            let mut new = to_text(with).replace("$&", whole);
            for (index, group) in groups.iter().enumerate() {
                let group = if group.is_nothing() { String::new() } else { group.to_text() };
                new = new.replace(&format!("${}", index + 1), &group);
            }
            out.push_str(&new);
        }
    }
    out.push_str(&text[from..]);
    Ok(out)
}

async fn list_method(
    world: &Rc<World>,
    object: &Value,
    list: &Rc<RefCell<Vec<Value>>>,
    name: &str,
    arguments: &[Value],
) -> Flow<Option<Value>> {
    let first = argument(arguments, 0);
    let length = list.borrow().len();
    let given = list.borrow().clone();
    let ask =
        async |index: usize, item: &Value| call(world, &first, None, vec![item.clone(), index.into(), object.clone()]).await;
    Ok(Some(match name {
        "push" => {
            list.borrow_mut().extend_from_slice(arguments);
            list.borrow().len().into()
        }
        "pop" => list.borrow_mut().pop().unwrap_or_default(),
        "shift" => {
            if length == 0 {
                Value::Undefined
            } else {
                list.borrow_mut().remove(0)
            }
        }
        "unshift" => {
            list.borrow_mut().splice(0..0, arguments.iter().cloned());
            list.borrow().len().into()
        }
        "splice" => {
            let from = position(&first, length, 0);
            let count = if arguments.len() > 1 { index(&argument(arguments, 1)).unwrap_or(0) } else { length };
            let to = from.saturating_add(count).min(length);
            Value::list(list.borrow_mut().splice(from..to, arguments.iter().skip(2).cloned()).collect::<Vec<_>>())
        }
        "slice" => {
            let (from, to) = (position(&first, length, 0), position(&argument(arguments, 1), length, length));
            Value::list(given.into_iter().take(to).skip(from))
        }
        "at" => given.get(position(&first, length, 0)).cloned().unwrap_or_default(),
        "concat" => {
            let mut all = given;
            for more in arguments {
                if let Value::List(more) = more { all.extend(more.borrow().iter().cloned()) } else { all.push(more.clone()) }
            }
            Value::list(all)
        }
        "join" => {
            let separator = if arguments.is_empty() { ",".to_owned() } else { to_text(&first) };
            let texts = given.iter().map(|item| if item.is_nothing() { String::new() } else { item.to_text() });
            texts.collect::<Vec<_>>().join(&separator).into()
        }
        "includes" => given.iter().any(|item| item.is_identical(&first) || item.is_same(&first)).into(),
        "indexOf" => given.iter().position(|item| item.is_same(&first)).map_or(Value::Number(-1.0), Value::from),
        "lastIndexOf" => given.iter().rposition(|item| item.is_same(&first)).map_or(Value::Number(-1.0), Value::from),
        "reverse" => {
            list.borrow_mut().reverse();
            object.clone()
        }
        "fill" => {
            list.borrow_mut().fill(first);
            object.clone()
        }
        "keys" => Value::list((0..length).map(Value::from)),
        "values" => Value::list(given),
        "entries" => Value::list(given.into_iter().enumerate().map(|(index, item)| Value::list([index.into(), item]))),
        "flat" => Value::list(flatten(&given, index(&first).unwrap_or(1))),
        "forEach" => {
            for (index, item) in given.iter().enumerate() {
                ask(index, item).await?;
            }
            Value::Undefined
        }
        "map" | "flatMap" => {
            let mut mapped = Vec::with_capacity(length);
            for (index, item) in given.iter().enumerate() {
                mapped.push(ask(index, item).await?);
            }
            Value::list(if name == "map" { mapped } else { flatten(&mapped, 1) })
        }
        "filter" => {
            let mut kept = Vec::new();
            for (index, item) in given.iter().enumerate() {
                if ask(index, item).await?.is_true() {
                    kept.push(item.clone());
                }
            }
            Value::list(kept)
        }
        "find" | "findIndex" | "some" | "every" => {
            let wanted = name != "every";
            let mut found = None;
            for (index, item) in given.iter().enumerate() {
                if ask(index, item).await?.is_true() == wanted {
                    found = Some((index, item.clone()));
                    break;
                }
            }
            match name {
                "find" => found.map_or(Value::Undefined, |(_, item)| item),
                "findIndex" => found.map_or(Value::Number(-1.0), |(index, _)| index.into()),
                "some" => found.is_some().into(),
                _ => found.is_none().into(),
            }
        }
        "findLast" => {
            for (index, item) in given.iter().enumerate().rev() {
                if ask(index, item).await?.is_true() {
                    return Ok(Some(item.clone()));
                }
            }
            Value::Undefined
        }
        "reduce" => {
            let mut items = given.into_iter().enumerate();
            let mut result = match arguments.get(1) {
                Some(initial) => initial.clone(),
                None => match items.next() {
                    Some((_, item)) => item,
                    None => return Err(Stop::type_error("Reduce of empty array with no initial value")),
                },
            };
            for (index, item) in items {
                result = call(world, &first, None, vec![result, item, index.into(), object.clone()]).await?;
            }
            result
        }
        "sort" => {
            let sorted = sort(world, given, &first).await?;
            *list.borrow_mut() = sorted;
            object.clone()
        }
        _ => return Ok(None),
    }))
}

fn flatten(items: &[Value], depth: usize) -> Vec<Value> {
    items
        .iter()
        .flat_map(|item| match item {
            Value::List(inner) if depth > 0 => flatten(&inner.borrow(), depth - 1),
            other => vec![other.clone()],
        })
        .collect()
}

/// Sorts by inserting, since the order may have to be asked from the test.
async fn sort(world: &Rc<World>, items: Vec<Value>, compare: &Value) -> Flow<Vec<Value>> {
    let mut sorted: Vec<Value> = Vec::with_capacity(items.len());
    for item in items {
        let (mut low, mut high) = (0, sorted.len());
        while low < high {
            let middle = usize::midpoint(low, high);
            let is_before = if compare.is_function() {
                to_number(&call(world, compare, None, vec![item.clone(), sorted[middle].clone()]).await?) < 0.0
            } else {
                item.to_text().encode_utf16().lt(sorted[middle].to_text().encode_utf16())
            };
            if is_before { high = middle } else { low = middle + 1 }
        }
        sorted.insert(low, item);
    }
    Ok(sorted)
}

async fn promise_method(world: &Rc<World>, promise: &Rc<Promise>, name: &str, arguments: Vec<Value>) -> Flow<Value> {
    let (world, promise, name) = (Rc::clone(world), Rc::clone(promise), Name::from(name));
    if !matches!(&*name, "then" | "catch" | "finally") {
        return Err(Stop::missing(&name));
    }
    let begun = Rc::clone(&world);
    let work = async move {
        let outcome = promise.wait().await;
        let handler = |at: usize| arguments.get(at).filter(|handler| handler.is_function());
        match (&*name, outcome) {
            ("finally", outcome) => {
                if let Some(handler) = handler(0) {
                    call_and_wait(&world, handler, Vec::new()).await?;
                }
                outcome
            }
            ("then", Ok(value)) => match handler(0) {
                Some(handler) => call_and_wait(&world, handler, vec![value]).await,
                None => Ok(value),
            },
            (_, Err(Stop::Thrown(error))) => match handler(usize::from(&*name == "then")) {
                Some(handler) => call_and_wait(&world, handler, vec![error]).await,
                None => Err(Stop::Thrown(error)),
            },
            (_, outcome) => outcome,
        }
    };
    Ok(Value::Promise(super::interpret::start(&begun, Box::pin(work)).await))
}

// --- objects made with `new` ---

/// Milliseconds since 1970.
pub struct Date(f64);

impl Host for Date {
    fn kind(&self) -> &'static str {
        "Date"
    }
    fn call(self: Rc<Self>, _: Rc<World>, method: Name, _: Vec<Value>) -> Local<Flow<Value>> {
        let outcome = match &*method {
            "getTime" | "valueOf" => Ok(self.0.into()),
            "toISOString" => Ok(iso_time(self.0).into()),
            _ => Err(Stop::gap(format_args!("{method}() of a date"))),
        };
        Box::pin(std::future::ready(outcome))
    }
    fn describe(&self) -> String {
        iso_time(self.0)
    }
}

pub fn date(milliseconds: f64) -> Value {
    Value::Host(Rc::new(Date(milliseconds)))
}

pub fn error(name: &str, message: &str) -> Value {
    Value::Error(Rc::new(Thrown { name: name.into(), message: message.into(), at: None, is_gap: false }))
}

#[expect(clippy::cast_possible_truncation, reason = "times of tests are far from the limits")]
fn iso_time(milliseconds: f64) -> String {
    let milliseconds = milliseconds as i64;
    let (days, rest) = (milliseconds.div_euclid(86_400_000), milliseconds.rem_euclid(86_400_000));
    // Days to a date, counting years from March so that leap days come last.
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted.rem_euclid(146_097);
    let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = if shifted_month < 10 { shifted_month + 3 } else { shifted_month - 9 };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    let (hour, minute, second) = (rest / 3_600_000, rest / 60_000 % 60, rest / 1000 % 60);
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{:03}Z", rest % 1000)
}

/// A `Set` or a `Map`.
pub struct Collection {
    is_map: bool,
    entries: RefCell<Vec<(Value, Value)>>,
}

impl Collection {
    fn items(&self) -> Vec<Value> {
        let entries = self.entries.borrow();
        let entries =
            entries.iter().map(|(key, value)| if self.is_map { Value::list([key.clone(), value.clone()]) } else { key.clone() });
        entries.collect()
    }

    fn put(&self, key: Value, value: Value) {
        let mut entries = self.entries.borrow_mut();
        match entries.iter_mut().find(|(known, _)| known.is_identical(&key)) {
            Some(entry) => entry.1 = value,
            None => entries.push((key, value)),
        }
    }
}

impl Host for Collection {
    fn kind(&self) -> &'static str {
        if self.is_map { "Map" } else { "Set" }
    }
    fn get(&self, name: &str) -> Option<Value> {
        (name == "size").then(|| self.entries.borrow().len().into())
    }
    fn call(self: Rc<Self>, world: Rc<World>, method: Name, arguments: Vec<Value>) -> Local<Flow<Value>> {
        Box::pin(async move {
            let key = argument(&arguments, 0);
            let found = self.entries.borrow().iter().position(|(known, _)| known.is_identical(&key));
            Ok(match (&*method, self.is_map) {
                ("has", _) => found.is_some().into(),
                ("get", true) => found.map_or(Value::Undefined, |at| self.entries.borrow()[at].1.clone()),
                ("add", false) => {
                    self.put(key.clone(), key);
                    Value::Host(self)
                }
                ("set", true) => {
                    self.put(key, argument(&arguments, 1));
                    Value::Host(self)
                }
                ("delete", _) => found.map(|at| self.entries.borrow_mut().remove(at)).is_some().into(),
                ("clear", _) => {
                    self.entries.borrow_mut().clear();
                    Value::Undefined
                }
                ("keys", _) => Value::list(self.entries.borrow().iter().map(|(key, _)| key.clone())),
                ("values", _) => Value::list(self.entries.borrow().iter().map(|(_, value)| value.clone())),
                ("entries", true) => Value::list(self.items()),
                ("forEach", _) => {
                    let entries = self.entries.borrow().clone();
                    for (key, value) in entries {
                        call(&world, &argument(&arguments, 0), None, vec![value, key]).await?;
                    }
                    Value::Undefined
                }
                _ => return Err(Stop::gap(format_args!("{method}() of a {}", self.kind()))),
            })
        })
    }
}

pub async fn construct(world: &Rc<World>, class: &str, arguments: Vec<Value>) -> Flow<Value> {
    let first = argument(&arguments, 0);
    Ok(match class {
        "Error" | "TypeError" | "RangeError" => {
            let message = if arguments.is_empty() { String::new() } else { first.to_text() };
            error(class, &message)
        }
        "Date" => match (first, arguments.len()) {
            (_, 0) => date(now()),
            (Value::Number(time), 1) => date(time),
            _ => return Err(Stop::gap("`new Date()` with something other than a number")),
        },
        "Set" | "Map" => {
            let collection = Collection { is_map: class == "Map", entries: RefCell::default() };
            if !first.is_nothing() {
                for item in iterate(&first)? {
                    if collection.is_map {
                        let mut pair = iterate(&item)?.into_iter();
                        collection.put(pair.next().unwrap_or_default(), pair.next().unwrap_or_default());
                    } else {
                        collection.put(item.clone(), item);
                    }
                }
            }
            Value::Host(Rc::new(collection))
        }
        "URL" => Address::value(Address::parse(&first, &argument(&arguments, 1))?),
        "URLSearchParams" => Query::value(Query::read(&first)?),
        "RegExp" => match first {
            Value::Regex(other) => regex(Arc::clone(&other.source), Arc::clone(&other.flags))?,
            other => {
                let flags = argument(&arguments, 1);
                regex(other.to_text().into(), if flags.is_nothing() { "".into() } else { flags.to_text().into() })?
            }
        },
        "Promise" => {
            let promise = Rc::new(Promise::default());
            let settle = |make: fn(Value) -> Flow<Value>| {
                let promise = Rc::clone(&promise);
                Value::pure("settle", move |arguments| {
                    promise.settle(make(argument(arguments, 0)));
                    Ok(Value::Undefined)
                })
            };
            let (resolve, reject) = (settle(Ok), settle(|error| Err(Stop::Thrown(error))));
            call(world, &first, None, vec![resolve, reject]).await?;
            Value::Promise(promise)
        }
        other => return Err(Stop::gap(format_args!("`new {other}()`"))),
    })
}

fn now() -> f64 {
    draw(Kind::Time, || {
        let since = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
        (since.as_secs_f64() * 1000.0).floor()
    })
}

// --- global names ---

fn namespace(name: &'static str, call: Option<Value>, members: Vec<(&'static str, Value)>) -> Value {
    let members: Fields = members.into_iter().map(|(name, value)| (Name::from(name), value)).collect();
    let body = move |world: Rc<World>, arguments: Vec<Value>| -> Local<Flow<Value>> {
        match &call {
            Some(call) => super::interpret::call(&world, call, None, arguments),
            None => Box::pin(std::future::ready(Err(Stop::missing(name)))),
        }
    };
    Value::Native(Rc::new(Native { name, body: Box::new(body), members }))
}

fn math(name: &'static str, compute: fn(f64) -> f64) -> (&'static str, Value) {
    (name, Value::pure(name, move |arguments| Ok(compute(to_number(&argument(arguments, 0))).into())))
}

fn extreme(name: &'static str, start: f64, pick: fn(f64, f64) -> f64) -> (&'static str, Value) {
    (name, Value::pure(name, move |arguments| Ok(arguments.iter().map(to_number).fold(start, pick).into())))
}

fn fields_of(value: &Value) -> Flow<Vec<(Value, Value)>> {
    Ok(match value {
        Value::Object(object) => {
            object.fields.borrow().iter().map(|(name, value)| (Value::Text(Arc::clone(name)), value.clone())).collect()
        }
        Value::List(list) => {
            list.borrow().iter().enumerate().map(|(index, item)| (index.to_string().into(), item.clone())).collect()
        }
        other if other.is_nothing() => return Err(Stop::type_error("Cannot convert undefined or null to object")),
        other => {
            only_local(other, "the fields")?;
            Vec::new()
        }
    })
}

/// Rounds halves up, as `Math.round` does.
fn round(value: f64) -> f64 {
    (value + 0.5).floor()
}

fn print(name: &'static str, is_error: bool) -> (&'static str, Value) {
    let body = move |world: Rc<World>, arguments: Vec<Value>| {
        let shown = arguments.iter().map(|value| value.as_text().map_or_else(|| value.show(), ToString::to_string));
        let line = shown.collect::<Vec<_>>().join(" ");
        if is_error {
            world.console.error_line(line)
        } else {
            world.console.line(line)
        }
        std::future::ready(Ok(Value::Undefined))
    };
    (name, Value::native(name, body))
}

/// `value` as text, indented by `indent` spaces a level unless that is 0.
fn stringify(value: &Value, indent: usize) -> Value {
    let Some(json) = value.to_json() else { return Value::Undefined };
    if indent == 0 {
        return json.to_string().into();
    }
    let spaces = " ".repeat(indent);
    let formatter = serde_json::ser::PrettyFormatter::with_indent(spaces.as_bytes());
    let mut out = Vec::new();
    let mut writer = serde_json::Serializer::with_formatter(&mut out, formatter);
    if serde::Serialize::serialize(&json, &mut writer).is_err() {
        return Value::Undefined;
    }
    String::from_utf8_lossy(&out).into_owned().into()
}

/// A number as the 32 bits that `&` and its like work on.
pub fn bits(value: &Value) -> i32 {
    const ALL: f64 = 4_294_967_296.0;
    let number = to_number(value);
    if !number.is_finite() {
        return 0;
    }
    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "it is between 0 and 2^32")]
    let bits = number.trunc().rem_euclid(ALL) as u32;
    bits.cast_signed()
}

/// Undoes [`encode`]; `keep` are characters that stay as they are.
fn decode(text: &str, keep: &str) -> Option<String> {
    let mut bytes = Vec::with_capacity(text.len());
    let mut rest = text.as_bytes();
    while let [first, after @ ..] = rest {
        rest = after;
        if *first != b'%' {
            bytes.push(*first);
            continue;
        }
        let code = after.get(..2)?;
        let byte = u8::from_str_radix(std::str::from_utf8(code).ok()?, 16).ok()?;
        if keep.as_bytes().contains(&byte) {
            bytes.push(b'%');
            bytes.extend(code);
        } else {
            bytes.push(byte);
        }
        rest = &after[2..];
    }
    String::from_utf8(bytes).ok()
}

fn encode(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')' => {
                out.push(byte.into())
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// The longest start of `text` that is a number.
fn leading_number(text: &str, allowed: &str) -> f64 {
    let text = text.trim_start();
    let end = text.find(|character: char| !character.is_ascii_digit() && !allowed.contains(character)).unwrap_or(text.len());
    (0..=end).rev().find_map(|end| text.get(..end)?.parse().ok()).unwrap_or(f64::NAN)
}

fn decoder(name: &'static str, keep: &'static str) -> Value {
    Value::pure(name, move |arguments| {
        let decoded = decode(&to_text(&argument(arguments, 0)), keep);
        decoded.map(Value::from).ok_or_else(|| Stop::named("URIError", "URI malformed".to_owned()))
    })
}

/// Every global name but `process`, which belongs to a run.
pub fn globals() -> Vec<(&'static str, Value)> {
    let object = vec![
        (
            "keys",
            Value::pure("keys", |arguments| Ok(Value::list(fields_of(&argument(arguments, 0))?.into_iter().map(|(key, _)| key)))),
        ),
        (
            "values",
            Value::pure("values", |arguments| {
                Ok(Value::list(fields_of(&argument(arguments, 0))?.into_iter().map(|(_, value)| value)))
            }),
        ),
        (
            "entries",
            Value::pure("entries", |arguments| {
                Ok(Value::list(fields_of(&argument(arguments, 0))?.into_iter().map(|(key, value)| Value::list([key, value]))))
            }),
        ),
        (
            "fromEntries",
            Value::pure("fromEntries", |arguments| {
                let mut fields = Fields::new();
                for pair in iterate(&argument(arguments, 0))? {
                    let mut pair = iterate(&pair)?.into_iter();
                    fields.insert(pair.next().unwrap_or_default().to_text().into(), pair.next().unwrap_or_default());
                }
                Ok(Value::object(fields))
            }),
        ),
        (
            "assign",
            Value::pure("assign", |arguments| {
                let target = argument(arguments, 0);
                if let Value::Object(object) = &target {
                    for more in arguments.iter().skip(1).filter(|more| !more.is_nothing()) {
                        let more = fields_of(more)?.into_iter().map(|(name, value)| (Name::from(name.to_text()), value));
                        object.fields.borrow_mut().extend(more);
                    }
                }
                Ok(target)
            }),
        ),
    ];
    let list = vec![
        ("isArray", Value::pure("isArray", |arguments| Ok(matches!(argument(arguments, 0), Value::List(_)).into()))),
        (
            "from",
            Value::native("from", |world, arguments| async move {
                let given = argument(&arguments, 0);
                let items = match &given {
                    Value::Object(_) => vec![Value::Undefined; index(&given.field("length")).unwrap_or(0)],
                    other => iterate(other)?,
                };
                let Some(change) = arguments.get(1) else { return Ok(Value::list(items)) };
                let mut changed = Vec::with_capacity(items.len());
                for (index, item) in items.into_iter().enumerate() {
                    changed.push(call(&world, change, None, vec![item, index.into()]).await?);
                }
                Ok(Value::list(changed))
            }),
        ),
    ];
    let json = vec![
        (
            "stringify",
            Value::pure("stringify", |arguments| {
                if !argument(arguments, 1).is_nothing() {
                    return Err(Stop::gap("JSON.stringify() with a replacer"));
                }
                only_local(&argument(arguments, 0), "the JSON")?;
                Ok(stringify(&argument(arguments, 0), index(&argument(arguments, 2)).unwrap_or(0)))
            }),
        ),
        (
            "parse",
            Value::pure("parse", |arguments| {
                let text = to_text(&argument(arguments, 0));
                let parsed =
                    serde_json::from_str(&text).map_err(|error| Stop::named("SyntaxError", format!("invalid JSON: {error}")))?;
                Ok(Value::from_json(&parsed))
            }),
        ),
    ];
    let numbers = vec![
        math("abs", f64::abs),
        math("ceil", f64::ceil),
        math("floor", f64::floor),
        math("round", round),
        math("sqrt", f64::sqrt),
        math("trunc", f64::trunc),
        extreme("max", f64::NEG_INFINITY, f64::max),
        extreme("min", f64::INFINITY, f64::min),
        (
            "pow",
            Value::pure("pow", |arguments| {
                Ok(to_number(&argument(arguments, 0)).powf(to_number(&argument(arguments, 1))).into())
            }),
        ),
        ("random", Value::native("random", |world, _| std::future::ready(Ok(world.random().into())))),
        ("PI", std::f64::consts::PI.into()),
    ];
    let is_whole = |value: &Value| value.as_number().is_some_and(|number| number.fract() == 0.0);
    let number = vec![
        ("isInteger", Value::pure("isInteger", move |arguments| Ok(is_whole(&argument(arguments, 0)).into()))),
        ("isNaN", Value::pure("isNaN", |arguments| Ok(argument(arguments, 0).as_number().is_some_and(f64::is_nan).into()))),
        (
            "isFinite",
            Value::pure("isFinite", |arguments| Ok(argument(arguments, 0).as_number().is_some_and(f64::is_finite).into())),
        ),
        ("MAX_SAFE_INTEGER", 9_007_199_254_740_991.0.into()),
    ];
    let promise = vec![
        ("resolve", Value::pure("resolve", |arguments| Ok(argument(arguments, 0)))),
        (
            "reject",
            Value::pure("reject", |arguments| {
                let promise = Promise::default();
                promise.settle(Err(Stop::Thrown(argument(arguments, 0))));
                Ok(Value::Promise(Rc::new(promise)))
            }),
        ),
    ];
    let error = |name: &'static str| {
        let make = Value::native(name, move |world, arguments| async move { construct(&world, name, arguments).await });
        (name, namespace(name, Some(make), Vec::new()))
    };
    let float = Value::pure("parseFloat", |arguments| Ok(leading_number(&to_text(&argument(arguments, 0)), "+-.eE").into()));
    let whole = Value::pure("parseInt", |arguments| match argument(arguments, 1) {
        Value::Undefined | Value::Number(10.0) => Ok(leading_number(&to_text(&argument(arguments, 0)), "+-").into()),
        _ => Err(Stop::gap("parseInt() with another base than 10")),
    });
    let wait = Value::native("setTimeout", |world, arguments| async move {
        let delay = Duration::from_secs_f64(to_number(&argument(&arguments, 1)).max(0.0) / 1000.0);
        super::steps::spawn(async move {
            tokio::time::sleep(delay).await;
            if let Err(stop) = call_and_wait(&world, &argument(&arguments, 0), Vec::new()).await {
                world.blame(stop);
            }
        });
        Ok(Value::Undefined)
    });
    let time = vec![("now", Value::pure("now", |_| Ok(now().into())))];
    let empty = |name: &'static str| (name, namespace(name, None, Vec::new()));
    vec![
        ("Object", namespace("Object", None, object)),
        ("Array", namespace("Array", None, list)),
        ("JSON", namespace("JSON", None, json)),
        ("Math", namespace("Math", None, numbers)),
        (
            "Number",
            namespace("Number", Some(Value::pure("Number", |arguments| Ok(to_number(&argument(arguments, 0)).into()))), number),
        ),
        (
            "String",
            namespace(
                "String",
                Some(Value::native("String", |world, arguments| async move {
                    Ok(super::bridge::text(&world, &argument(&arguments, 0)).await?.into())
                })),
                Vec::new(),
            ),
        ),
        ("Boolean", Value::pure("Boolean", |arguments| Ok(argument(arguments, 0).is_true().into()))),
        ("Promise", namespace("Promise", None, promise)),
        ("Date", namespace("Date", None, time)),
        (
            "console",
            namespace(
                "console",
                None,
                vec![print("log", false), print("info", false), print("warn", true), print("error", true)],
            ),
        ),
        ("setTimeout", wait),
        ("parseFloat", float),
        ("parseInt", whole),
        ("decodeURIComponent", decoder("decodeURIComponent", "")),
        ("decodeURI", decoder("decodeURI", ";/?:@&=+$,#")),
        (
            "encodeURIComponent",
            Value::pure("encodeURIComponent", |arguments| Ok(encode(&to_text(&argument(arguments, 0))).into())),
        ),
        ("NaN", f64::NAN.into()),
        ("Infinity", f64::INFINITY.into()),
        error("Error"),
        error("TypeError"),
        error("RangeError"),
        ("Buffer", namespace("Buffer", None, super::web::buffer())),
        empty("URL"),
        empty("URLSearchParams"),
        empty("Set"),
        empty("Map"),
        empty("RegExp"),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_times_like_javascript() {
        assert_eq!(iso_time(0.0), "1970-01-01T00:00:00.000Z");
        assert_eq!(iso_time(1_709_210_096_007.0), "2024-02-29T12:34:56.007Z");
    }

    #[test]
    fn reads_numbers_at_the_start_of_a_text() {
        assert_eq!(leading_number("12px", "+-"), 12.0);
        assert_eq!(leading_number(" 1.5e", "+-.eE"), 1.5);
        assert!(leading_number("x1", "+-").is_nan());
    }
}
