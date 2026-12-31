//! What JavaScript itself brings along: methods of texts and lists, and global names.

use std::{
    cell::RefCell,
    cmp::Ordering,
    collections::{HashMap, VecDeque},
    ops::Range,
    rc::Rc,
    sync::Arc,
    thread::available_parallelism,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use everytest_language::{Name, SYMBOL};

use super::{
    World,
    bigint::Big,
    bridge::only_local,
    date,
    interpret::{call, call_and_wait},
    iterators::{Generator, ITERATOR, Steps, Symbol},
    journal::{Kind, draw},
    promises,
    proxies::Proxy,
    value::{Fields, Flow, Host, List, Local, Native, Promise, Regex, Stop, Thrown, Value},
    web::{Address, Bytes, Query},
};

/// Every method below, for telling whether a file can run before it does.
pub const METHODS: &[&str] = &[
    "UTC",
    "abs",
    "add",
    "addInitializer",
    "all",
    "allSettled",
    "alloc",
    "any",
    "append",
    "apply",
    "assign",
    "at",
    "bind",
    "byteLength",
    "call",
    "catch",
    "ceil",
    "charAt",
    "charCodeAt",
    "clear",
    "clz32",
    "concat",
    "cos",
    "delete",
    "endsWith",
    "entries",
    "equals",
    "error",
    "every",
    "exec",
    "exp",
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
    "getAll",
    "getDate",
    "getDay",
    "getFullYear",
    "getHours",
    "getMilliseconds",
    "getMinutes",
    "getMonth",
    "getSeconds",
    "getTime",
    "getTimezoneOffset",
    "getUTCDate",
    "getUTCDay",
    "getUTCFullYear",
    "getUTCHours",
    "getUTCMilliseconds",
    "getUTCMinutes",
    "getUTCMonth",
    "getUTCSeconds",
    "has",
    "hasOwnProperty",
    "includes",
    "indexOf",
    "info",
    "isArray",
    "isBuffer",
    "isFinite",
    "hypot",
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
    "next",
    "now",
    "padEnd",
    "padStart",
    "parse",
    "pop",
    "pow",
    "push",
    "race",
    "random",
    "readInt16BE",
    "readInt16LE",
    "readInt32BE",
    "readInt32LE",
    "readInt8",
    "readIntBE",
    "readIntLE",
    "readUInt16BE",
    "readUInt16LE",
    "readUInt32BE",
    "readUInt32LE",
    "readUInt8",
    "readUIntBE",
    "readUIntLE",
    "reduce",
    "reject",
    "repeat",
    "replace",
    "replaceAll",
    "resolve",
    "reverse",
    "round",
    "set",
    "setDate",
    "setFullYear",
    "setHours",
    "setMilliseconds",
    "setMinutes",
    "setMonth",
    "setSeconds",
    "setTime",
    "setUTCDate",
    "setUTCFullYear",
    "setUTCHours",
    "setUTCMilliseconds",
    "setUTCMinutes",
    "setUTCMonth",
    "setUTCSeconds",
    "shift",
    "sign",
    "sin",
    "slice",
    "some",
    "sort",
    "splice",
    "split",
    "sqrt",
    "startsWith",
    "stringify",
    "subarray",
    "substring",
    "tan",
    "test",
    "then",
    "time",
    "timeEnd",
    "timeLog",
    "toArray",
    "toDateString",
    "toFixed",
    "toGMTString",
    "toISOString",
    "toJSON",
    "toLocaleDateString",
    "toLocaleLowerCase",
    "toLocaleString",
    "toLocaleTimeString",
    "toLocaleUpperCase",
    "toLowerCase",
    "toString",
    "toTimeString",
    "toUTCString",
    "toUpperCase",
    "trim",
    "trimEnd",
    "trimStart",
    "trunc",
    "unshift",
    "valueOf",
    "values",
    "warn",
    "withResolvers",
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
    let big = || value.as_host::<Big>().map(|big| big.as_number());
    date::time_of(value).or_else(big).unwrap_or_else(|| value.to_number())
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
        other if let Some(collection) = other.as_host::<Collection>() => Ok(collection.items()),
        other if let Some(query) = other.as_host::<Query>() => Ok(query.items()),
        other if let Some(bytes) = other.as_host::<Bytes>() => Ok(bytes.numbers()),
        other if let Some(rest) = other.as_host::<Cursor>() => Ok(rest.0.take().into()),
        other if let Some(generator) = other.as_host::<Generator>() => generator.rest(),
        other if super::bridge::holds_remote(other) => Err(Stop::gap("going through something that lives in Node")),
        other => Err(Stop::type_error(format!("{} is not iterable", other.show()))),
    }
}

/// What goes through things one by one, such as `map.keys()`.
pub struct Cursor(RefCell<VecDeque<Value>>);

impl Cursor {
    pub fn over(items: impl IntoIterator<Item = Value>) -> Value {
        Value::Host(Rc::new(Self(RefCell::new(items.into_iter().collect()))))
    }
}

impl Host for Cursor {
    fn kind(&self) -> &'static str {
        "Iterator"
    }

    fn call(self: Rc<Self>, world: Rc<World>, method: Name, arguments: Vec<Value>) -> Local<Flow<Value>> {
        Box::pin(async move {
            if *method == *"next" {
                let next = self.0.borrow_mut().pop_front();
                let fields = [("done", next.is_none().into()), ("value", next.unwrap_or_default())];
                return Ok(Value::object(fields.into_iter().map(|(name, value)| (Name::from(name), value)).collect()));
            }
            let rest = Value::list(Vec::from(self.0.take()));
            match &*method {
                "toArray" => Ok(rest),
                "every" | "find" | "forEach" | "reduce" | "some" => call_method(&world, &rest, &method, arguments).await,
                "filter" | "flatMap" | "map" => Ok(Self::over(iterate(&call_method(&world, &rest, &method, arguments).await?)?)),
                _ => Err(Stop::gap(format_args!("{method}() of an iterator"))),
            }
        })
    }

    fn takes_time(&self, _: &str) -> bool {
        false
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
        (Value::List(list), _) => list.members.borrow().get(name).cloned().unwrap_or_default(),
        (Value::Regex(regex), "source") => Value::Text(Arc::clone(&regex.source)),
        (Value::Regex(regex), "flags") => Value::Text(Arc::clone(&regex.flags)),
        (Value::Error(error), "message") => error.message.as_str().into(),
        (Value::Error(error), "name") => Value::Text(Arc::clone(&error.name)),
        (Value::Error(error), name) if error.members.borrow().contains_key(name) => error.members.borrow()[name].clone(),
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
        (Value::Function(closure), "name") => closure.function.name.clone().map_or_else(|| "".into(), Value::Text),
        (Value::Native(native), _) => native.members.get(name).cloned().unwrap_or_default(),
        _ => Value::Undefined,
    })
}

pub fn argument(arguments: &[Value], at: usize) -> Value {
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

/// How many items `lastIndexOf` looks at when it starts at `value`.
#[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, clippy::cast_precision_loss, reason = "clamped to the length")]
fn count_up_to(value: &Value, length: usize) -> usize {
    let at = to_number(value).trunc();
    let at = if at.is_nan() { 0.0 } else { at };
    let from_start = if at < 0.0 { at + length as f64 } else { at };
    (from_start + 1.0).clamp(0.0, length as f64) as usize
}

/// Looks for `part` with a method of texts that is told where to start, or where to end. Places count UTF-16, as in JavaScript.
#[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, clippy::cast_precision_loss, reason = "clamped to the length")]
fn look_from(text: &str, name: &str, part: &str, place: &Value) -> Value {
    let (units, part): (Vec<u16>, Vec<u16>) = (text.encode_utf16().collect(), part.encode_utf16().collect());
    let number = to_number(place);
    let at = match name {
        "endsWith" if matches!(place, Value::Undefined) => units.len(),
        "lastIndexOf" if number.is_nan() => units.len(),
        _ => number.clamp(0.0, units.len() as f64) as usize,
    };
    let is_at = |from: &usize| units[*from..].starts_with(&part);
    let found = match name {
        "startsWith" => return is_at(&at).into(),
        "endsWith" => return units[..at].ends_with(&part).into(),
        "lastIndexOf" => (0..=at).rev().find(is_at),
        _ => (at..=units.len()).find(is_at),
    };
    if name == "includes" { found.is_some().into() } else { found.map_or(Value::Number(-1.0), Value::from) }
}

/// A number with commas, as English writes it.
fn grouped(number: f64, arguments: &[Value]) -> Flow<String> {
    let (language, options) = (argument(arguments, 0), argument(arguments, 1));
    let is_english = language.is_nothing() || language.as_text().is_some_and(|text| &**text == "en-US" || &**text == "en");
    let known = |name: &Name| matches!(&**name, "minimumFractionDigits" | "maximumFractionDigits");
    let is_known = if let Value::Object(object) = &options { object.fields.borrow().keys().all(known) } else { true };
    if !is_english || !is_known {
        return Err(Stop::gap("toLocaleString() with this language or these options"));
    }
    if !number.is_finite() {
        return Ok(if number.is_nan() {
            "NaN"
        } else if number > 0.0 {
            "∞"
        } else {
            "-∞"
        }
        .to_owned());
    }
    let fewest = index(&options.field("minimumFractionDigits")).unwrap_or(0);
    let most = index(&options.field("maximumFractionDigits")).unwrap_or(3.max(fewest));
    let text = format!("{:.most$}", number.abs());
    let (whole, part) = text.split_once('.').unwrap_or((&text, ""));
    let kept = part.trim_end_matches('0').len().max(fewest);
    let mut out = if number < 0.0 { "-".to_owned() } else { String::new() };
    for (at, digit) in whole.chars().enumerate() {
        if at > 0 && (whole.len() - at).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    if kept > 0 {
        out.push('.');
        out.push_str(&part[..kept]);
    }
    Ok(out)
}

/// A number in another base, with up to 52 digits after the point.
#[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, clippy::cast_precision_loss, reason = "digits are small")]
fn in_radix(number: f64, radix: usize) -> String {
    if radix == 10 || !(2..=36).contains(&radix) || !number.is_finite() {
        return super::value::number_to_text(number);
    }
    let digit = |value: f64| char::from_digit(value as u32, radix as u32).unwrap_or('0');
    let (mut whole, mut part) = (number.abs().trunc(), number.abs().fract());
    let mut digits = Vec::new();
    while whole >= 1.0 || digits.is_empty() {
        digits.push(digit(whole % radix as f64));
        whole = (whole / radix as f64).trunc();
    }
    let mut out: String = (number < 0.0).then_some('-').into_iter().chain(digits.into_iter().rev()).collect();
    if part > 0.0 {
        out.push('.');
        for _ in 0..52 {
            part *= radix as f64;
            out.push(digit(part.trunc()));
            part = part.fract();
            if part == 0.0 {
                break;
            }
        }
    }
    out
}

/// `structuredClone(value)`
fn deep_copy(value: &Value) -> Flow<Value> {
    Ok(match value {
        Value::List(list) => Value::list(list.borrow().iter().map(deep_copy).collect::<Flow<Vec<_>>>()?),
        Value::Object(object) => {
            let fields = object.fields.borrow();
            let fields = fields.iter().filter(|(name, _)| !name.starts_with(SYMBOL));
            Value::object(fields.map(|(name, value)| Ok((Arc::clone(name), deep_copy(value)?))).collect::<Flow<Fields>>()?)
        }
        other if let Some(collection) = other.as_host::<Collection>() => {
            let entries = collection.entries.borrow();
            let entries = entries.iter().map(|(key, value)| Ok((deep_copy(key)?, deep_copy(value)?)));
            let entries = RefCell::new(entries.collect::<Flow<Vec<_>>>()?);
            Value::Host(Rc::new(Collection { is_map: collection.is_map, is_weak: false, entries }))
        }
        other if other.as_host::<date::Date>().is_some() => date::construct(std::slice::from_ref(other)),
        other if other.is_function() || matches!(other, Value::Class(_) | Value::Promise(_)) => {
            return Err(Stop::named("DataCloneError", format!("{} could not be cloned.", other.show())));
        }
        other => {
            only_local(other, "copying")?;
            other.clone()
        }
    })
}

pub async fn call_method(world: &Rc<World>, object: &Value, name: &str, arguments: Vec<Value>) -> Flow<Value> {
    if name == ITERATOR {
        return Ok(Cursor::over(iterate(object)?));
    }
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
            "toString" => Some(in_radix(*number, index(&argument(&arguments, 0)).unwrap_or(10)).into()),
            "toLocaleString" => Some(grouped(*number, &arguments)?.into()),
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
    regex.compiled().find(text).map_or(Value::Null, |found| matched(&found, text))
}

/// The parts of a match, with where it is and the parts that have a name.
fn matched(found: &regress::Match, text: &str) -> Value {
    let part = |range: Option<Range<usize>>| range.and_then(|range| text.get(range)).map_or(Value::Undefined, Value::from);
    let groups: Fields = found.named_groups().map(|(name, range)| (Name::from(name), part(range))).collect();
    let parts = Value::list((0..=found.captures.len()).map(|group| part(found.group(group))));
    let members = [
        ("index", text[..found.start()].encode_utf16().count().into()),
        ("input", text.into()),
        ("groups", if groups.is_empty() { Value::Undefined } else { Value::object(groups) }),
    ];
    with_members(parts, members)
}

fn with_members<const N: usize>(list: Value, members: [(&str, Value); N]) -> Value {
    if let Value::List(list) = &list {
        list.members.borrow_mut().extend(members.into_iter().map(|(name, value)| (Name::from(name), value)));
    }
    list
}

/// What a function that is written before a template gets first.
pub fn texts(texts: &[Name], raw: &[Name]) -> Value {
    let list = |texts: &[Name]| Value::list(texts.iter().cloned().map(Value::Text));
    with_members(list(texts), [("raw", list(raw))])
}

async fn text_method(world: &Rc<World>, text: &str, name: &str, arguments: &[Value]) -> Flow<Option<Value>> {
    let first = argument(arguments, 0);
    let slice =
        |from: usize, to: usize| -> Value { text.chars().skip(from).take(to.saturating_sub(from)).collect::<String>().into() };
    let length = || text.chars().count();
    let place =
        |found: Option<usize>| -> Value { found.map_or(Value::Number(-1.0), |at| text[..at].encode_utf16().count().into()) };
    Ok(Some(match name {
        "includes" | "startsWith" | "endsWith" | "indexOf" | "lastIndexOf" if arguments.len() > 1 => {
            look_from(text, name, &to_text(&first), &arguments[1])
        }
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
            Cursor::over(regex.compiled().find_iter(text).map(|found| matched(&found, text)))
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

async fn list_method(world: &Rc<World>, object: &Value, list: &Rc<List>, name: &str, arguments: &[Value]) -> Flow<Option<Value>> {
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
        "includes" => {
            let from = position(&argument(arguments, 1), length, 0);
            given[from..].iter().any(|item| item.is_identical(&first) || item.is_same(&first)).into()
        }
        "indexOf" => {
            let from = position(&argument(arguments, 1), length, 0);
            let found = given[from..].iter().position(|item| item.is_same(&first));
            found.map_or(Value::Number(-1.0), |at| (from + at).into())
        }
        "lastIndexOf" => {
            let count = arguments.get(1).map_or(length, |last| count_up_to(last, length));
            given[..count].iter().rposition(|item| item.is_same(&first)).map_or(Value::Number(-1.0), Value::from)
        }
        "reverse" => {
            list.borrow_mut().reverse();
            object.clone()
        }
        "fill" => {
            let (from, to) = (position(&argument(arguments, 1), length, 0), position(&argument(arguments, 2), length, length));
            list.borrow_mut()[from.min(to)..to].fill(first);
            object.clone()
        }
        "keys" => Cursor::over((0..length).map(Value::from)),
        "values" => Cursor::over(given),
        "entries" => Cursor::over(given.into_iter().enumerate().map(|(index, item)| Value::list([index.into(), item]))),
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
        let outcome = super::interpret::wait(Value::Promise(promise)).await;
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

/// Those that every test knows.
pub const ERRORS: &[&str] = &["Error", "EvalError", "RangeError", "ReferenceError", "SyntaxError", "TypeError", "URIError"];

pub fn error(name: &str, message: &str) -> Value {
    Value::Error(Rc::new(Thrown {
        name: name.into(),
        message: message.into(),
        at: None,
        is_gap: false,
        object: None,
        members: RefCell::default(),
    }))
}

/// A `Set` or a `Map`.
pub struct Collection {
    is_map: bool,
    /// Whether it holds its keys only for as long as something else does, which nobody can see.
    is_weak: bool,
    entries: RefCell<Vec<(Value, Value)>>,
}

impl Collection {
    /// A `Map`.
    pub fn map(entries: Vec<(Value, Value)>) -> Self {
        Self { is_map: true, is_weak: false, entries: entries.into() }
    }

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
        match (self.is_map, self.is_weak) {
            (true, false) => "Map",
            (false, false) => "Set",
            (true, true) => "WeakMap",
            (false, true) => "WeakSet",
        }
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
                ("keys", _) => Cursor::over(self.entries.borrow().iter().map(|(key, _)| key.clone())),
                ("values", _) => Cursor::over(self.entries.borrow().iter().map(|(_, value)| value.clone())),
                ("entries", true) => Cursor::over(self.items()),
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
        "AggregateError" => {
            let message = argument(&arguments, 1);
            let error = error(class, &if message.is_nothing() { String::new() } else { message.to_text().to_string() });
            let Value::List(errors) = first else { return Err(Stop::gap("an AggregateError of something that is no list")) };
            if let Value::Error(error) = &error {
                error.members.borrow_mut().insert("errors".into(), Value::list(errors.borrow().iter().cloned()));
            }
            error
        }
        name if ERRORS.contains(&name) => {
            let message = if first.is_nothing() { String::new() } else { first.to_text() };
            let error = error(class, &message);
            if let (Value::Error(error), Value::Object(options)) = (&error, argument(&arguments, 1))
                && let Some(cause) = options.fields.borrow().get("cause")
            {
                error.members.borrow_mut().insert("cause".into(), cause.clone());
            }
            error
        }
        "Array" => array(&arguments)?,
        "Date" => {
            arguments.iter().try_for_each(|value| only_local(value, "the number"))?;
            date::construct(&arguments)
        }
        "Set" | "Map" | "WeakSet" | "WeakMap" => {
            let collection =
                Collection { is_map: class.ends_with("Map"), is_weak: class.starts_with("Weak"), entries: RefCell::default() };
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
        "Proxy" => Proxy::value(first, argument(&arguments, 1)),
        "Promise" => promises::construct(world, &first).await?,
        other => return Err(Stop::gap(format_args!("`new {other}()`"))),
    })
}

/// `Array(3)` has three places, and `Array(1, 2)` these two items.
fn array(arguments: &[Value]) -> Flow<Value> {
    const MOST: usize = 10_000_000;
    let [Value::Number(length)] = arguments else { return Ok(Value::list(arguments.iter().cloned())) };
    match index(&Value::from(*length)) {
        Some(length) if length <= MOST => Ok(Value::list(vec![Value::Undefined; length])),
        _ if length.fract() == 0.0 && (0.0..=f64::from(u32::MAX)).contains(length) => {
            Err(Stop::gap(format_args!("an array of {length} items")))
        }
        _ => Err(Stop::named("RangeError", "Invalid array length".to_owned())),
    }
}

pub fn now() -> f64 {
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

/// A function that takes numbers, or what stands for one.
fn counting(name: &'static str, compute: impl Fn(&[Value]) -> f64 + 'static) -> (&'static str, Value) {
    let body = move |arguments: &[Value]| {
        arguments.iter().try_for_each(|value| only_local(value, "the number"))?;
        Ok(compute(arguments).into())
    };
    (name, Value::pure(name, body))
}

fn math(name: &'static str, compute: fn(f64) -> f64) -> (&'static str, Value) {
    counting(name, move |arguments| compute(to_number(&argument(arguments, 0))))
}

fn extreme(name: &'static str, start: f64, pick: fn(f64, f64) -> f64) -> (&'static str, Value) {
    counting(name, move |arguments| arguments.iter().map(to_number).fold(start, pick))
}

fn fields_of(value: &Value) -> Flow<Vec<(Value, Value)>> {
    Ok(match value {
        Value::Object(object) => {
            let fields = object.fields.borrow();
            let named = fields.iter().filter(|(name, _)| !name.starts_with(SYMBOL));
            named.map(|(name, value)| (Value::Text(Arc::clone(name)), value.clone())).collect()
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
        tell(&world, in_a_line(&arguments) + "\n", is_error);
        std::future::ready(Ok(Value::Undefined))
    };
    (name, Value::native(name, body))
}

fn in_a_line(values: &[Value]) -> String {
    let shown = values.iter().map(|value| value.as_text().map_or_else(|| value.show(), ToString::to_string));
    shown.collect::<Vec<_>>().join(" ")
}

/// `console.time` and what belongs to it.
fn stopwatches() -> [(&'static str, Value); 3] {
    let running: Rc<RefCell<HashMap<String, Instant>>> = Rc::default();
    ["time", "timeLog", "timeEnd"].map(|name| {
        let running = Rc::clone(&running);
        let body = move |world: Rc<World>, arguments: Vec<Value>| {
            let label = match argument(&arguments, 0) {
                Value::Undefined => "default".to_owned(),
                label => to_text(&label).to_string(),
            };
            let mut running = running.borrow_mut();
            let began = running.get(&label).copied();
            let warn = |said| tell(&world, format!("(node:{}) Warning: {said} for console.{name}()\n", std::process::id()), true);
            match (name, began) {
                ("time", None) => drop(running.insert(label, Instant::now())),
                ("time", Some(_)) => warn(format!("Label '{label}' already exists")),
                (_, None) => warn(format!("No such label '{label}'")),
                (_, Some(began)) => {
                    let mut line = format!("{label}: {}", duration(began.elapsed()));
                    if name == "timeEnd" {
                        running.remove(&label);
                    } else if let Some(more @ [_, ..]) = arguments.get(1..) {
                        line = format!("{line} {}", in_a_line(more));
                    }
                    tell(&world, line + "\n", false);
                }
            }
            std::future::ready(Ok(Value::Undefined))
        };
        (name, Value::native(name, body))
    })
}

/// A duration as Node's console writes it.
fn duration(duration: Duration) -> String {
    let seconds = duration.as_secs_f64();
    let (hours, minutes) = (duration.as_secs() / 3600, duration.as_secs() / 60 % 60);
    let rest = seconds - (hours * 3600 + minutes * 60) as f64;
    match (hours, minutes) {
        (0, 0) if seconds < 1.0 => {
            let shown = format!("{:.3}", seconds * 1000.0);
            format!("{}ms", shown.trim_end_matches('0').trim_end_matches('.'))
        }
        (0, 0) => format!("{seconds:.3}s"),
        (0, _) => format!("{minutes}:{rest:06.3} (m:ss.mmm)"),
        _ => format!("{hours}:{minutes:02}:{rest:06.3} (h:mm:ss.mmm)"),
    }
}

/// `process.stdout.write` and its like.
pub fn print_as_is(is_error: bool) -> (&'static str, Value) {
    let body = move |world: Rc<World>, arguments: Vec<Value>| {
        tell(&world, to_text(&argument(&arguments, 0)), is_error);
        std::future::ready(Ok(true.into()))
    };
    ("write", Value::native("write", body))
}

fn tell(world: &World, text: String, is_error: bool) {
    let kind = if is_error { crate::Output::Err } else { crate::Output::Out };
    world.tracers.printed(&text, is_error);
    world.console.told(kind(text));
}

/// Calls `change` with every part of a value, those further in first if `inner_first`, and answers what it makes of them.
fn changed(world: Rc<World>, change: Value, holder: Value, key: Name, inner_first: bool) -> Local<Flow<Value>> {
    Box::pin(async move {
        let itself = match &holder {
            Value::List(items) => key.parse::<usize>().ok().and_then(|at| items.borrow().get(at).cloned()).unwrap_or_default(),
            other => other.field(&key),
        };
        let own = |value| call(&world, &change, Some(holder.clone()), vec![Value::Text(Arc::clone(&key)), value]);
        let mut value = if inner_first { itself } else { own(itself).await? };
        let part = |value: &Value, key: Name| changed(Rc::clone(&world), change.clone(), value.clone(), key, inner_first);
        match &value {
            Value::List(items) => {
                let count = items.borrow().len();
                let mut made = Vec::with_capacity(count);
                for at in 0..count {
                    made.push(part(&value, at.to_string().into()).await?);
                }
                value = Value::list(made);
            }
            Value::Object(object) => {
                let names: Vec<_> = object.fields.borrow().keys().cloned().collect();
                let mut made = Fields::new();
                for name in names {
                    let kept = part(&value, Arc::clone(&name)).await?;
                    if !matches!(kept, Value::Undefined) {
                        made.insert(name, kept);
                    }
                }
                value = Value::object(made);
            }
            _ => {}
        }
        if inner_first { own(value).await } else { Ok(value) }
    })
}

/// The value with only these fields in its objects.
fn only_fields(value: &Value, names: &[Value]) -> Value {
    match value {
        Value::List(items) => Value::list(items.borrow().iter().map(|item| only_fields(item, names)).collect::<Vec<_>>()),
        Value::Object(object) => {
            let fields = object.fields.borrow();
            let kept = names.iter().map(|name| Name::from(name.to_text()));
            Value::object(kept.filter_map(|name| Some((Arc::clone(&name), only_fields(fields.get(&name)?, names)))).collect())
        }
        other => other.clone(),
    }
}

/// `value` as text, with `indent` before each line for every level it is at, unless that is empty.
fn stringify(value: &Value, indent: &str) -> Value {
    let Some(json) = value.to_json() else { return Value::Undefined };
    if indent.is_empty() {
        return json.to_string().into();
    }
    let formatter = serde_json::ser::PrettyFormatter::with_indent(indent.as_bytes());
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

fn whole_number(text: &str, base: &Value) -> f64 {
    let text = text.trim_start();
    let (sign, digits) = match text.strip_prefix('-') {
        Some(rest) => (-1.0, rest),
        None => (1.0, text.strip_prefix('+').unwrap_or(text)),
    };
    let hexadecimal = digits.strip_prefix("0x").or_else(|| digits.strip_prefix("0X"));
    let (base, digits) = match (base.as_number().unwrap_or_default(), hexadecimal) {
        (0.0 | 16.0, Some(digits)) => (16, digits),
        (0.0, None) => (10, digits),
        (base, _) if (2.0..=36.0).contains(&base) => (base as u32, digits),
        _ => return f64::NAN,
    };
    let known = digits.chars().map_while(|digit| digit.to_digit(base)).map(f64::from);
    known.reduce(|number, digit| number * f64::from(base) + digit).map_or(f64::NAN, |number| sign * number)
}

fn decoder(name: &'static str, keep: &'static str) -> Value {
    Value::pure(name, move |arguments| {
        let decoded = decode(&to_text(&argument(arguments, 0)), keep);
        decoded.map(Value::from).ok_or_else(|| Stop::named("URIError", "URI malformed".to_owned()))
    })
}

/// Every global name but `process`, which belongs to a run.
/// What Node says about the machine here. In a page it is the browser's own.
fn navigator() -> [(&'static str, Value); 5] {
    let platform = match (std::env::consts::OS, std::env::consts::ARCH) {
        ("macos", _) => "MacIntel",
        ("windows", _) => "Win32",
        ("linux", "aarch64") => "Linux arm64",
        _ => "Linux x86_64",
    };
    [
        ("hardwareConcurrency", available_parallelism().map_or(1, usize::from).into()),
        ("language", "en-US".into()),
        ("languages", Value::list(["en-US".into()])),
        ("platform", platform.into()),
        ("userAgent", "Node.js/24".into()),
    ]
}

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
                    Value::Object(object) if object.fields.borrow().contains_key("length") => {
                        vec![Value::Undefined; index(&given.field("length")).unwrap_or(0)]
                    }
                    _ => Steps::over(&world, given).await?.all(&world).await?,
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
            Value::native("stringify", |world, arguments| async move {
                let value = argument(&arguments, 0);
                only_local(&value, "the JSON")?;
                let value = match argument(&arguments, 1) {
                    Value::List(names) => only_fields(&value, &names.borrow()),
                    change if change.is_function() => {
                        let holder = Value::object([("".into(), value)].into_iter().collect());
                        changed(world, change, holder, "".into(), false).await?
                    }
                    _ => value,
                };
                let indent = match argument(&arguments, 2) {
                    Value::Text(text) => text.chars().take(10).collect(),
                    count => " ".repeat(index(&count).unwrap_or(0).min(10)),
                };
                Ok(stringify(&value, &indent))
            }),
        ),
        (
            "parse",
            Value::native("parse", |world, arguments| async move {
                let text = to_text(&argument(&arguments, 0));
                let parsed =
                    serde_json::from_str(&text).map_err(|error| Stop::named("SyntaxError", format!("invalid JSON: {error}")))?;
                let value = Value::from_json(&parsed);
                let change = argument(&arguments, 1);
                if !change.is_function() {
                    return Ok(value);
                }
                let holder = Value::object([("".into(), value)].into_iter().collect());
                changed(world, change, holder, "".into(), true).await
            }),
        ),
    ];
    let numbers = vec![
        math("abs", f64::abs),
        math("ceil", f64::ceil),
        counting("clz32", |arguments| bits(&argument(arguments, 0)).leading_zeros().into()),
        math("cos", f64::cos),
        math("exp", f64::exp),
        math("floor", f64::floor),
        math("log", f64::ln),
        math("round", round),
        math("sign", |number| if number == 0.0 || number.is_nan() { number } else { number.signum() }),
        math("sin", f64::sin),
        math("sqrt", f64::sqrt),
        math("tan", f64::tan),
        math("trunc", f64::trunc),
        extreme("hypot", 0.0, f64::hypot),
        extreme("max", f64::NEG_INFINITY, f64::max),
        extreme("min", f64::INFINITY, f64::min),
        counting("pow", |arguments| to_number(&argument(arguments, 0)).powf(to_number(&argument(arguments, 1)))),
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
    let error = |name: &'static str| {
        let make = Value::native(name, move |world, arguments| async move { construct(&world, name, arguments).await });
        (name, namespace(name, Some(make), Vec::new()))
    };
    let float = counting("parseFloat", |arguments| leading_number(&to_text(&argument(arguments, 0)), "+-.eE"));
    let whole = counting("parseInt", |arguments| whole_number(&to_text(&argument(arguments, 0)), &argument(arguments, 1)));
    let time = vec![
        ("now", Value::pure("now", |_| Ok(now().into()))),
        counting("UTC", date::utc),
        ("parse", Value::pure("parse", |arguments| Ok(date::parse(&argument(arguments, 0).to_text()).into()))),
    ];
    let (symbol, symbols) = Symbol::global();
    let empty = |name: &'static str| (name, namespace(name, None, Vec::new()));
    vec![
        ("Object", namespace("Object", None, object)),
        ("Array", namespace("Array", Some(Value::pure("Array", array)), list)),
        ("JSON", namespace("JSON", None, json)),
        ("Math", namespace("Math", None, numbers)),
        (
            "Number",
            namespace(
                "Number",
                Some(Value::native("Number", |world, arguments| async move {
                    Ok(super::bridge::number(&world, &argument(&arguments, 0)).await?.into())
                })),
                number,
            ),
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
        ("Promise", namespace("Promise", None, promises::members())),
        ("Date", namespace("Date", Some(Value::pure("Date", |_| Ok(date::construct(&[]).to_text().into()))), time)),
        (
            "console",
            namespace(
                "console",
                None,
                [print("log", false), print("info", false), print("warn", true), print("error", true)]
                    .into_iter()
                    .chain(stopwatches())
                    .collect(),
            ),
        ),
        ("navigator", Value::object(navigator().into_iter().map(|(name, value)| (Name::from(name), value)).collect())),
        float,
        whole,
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
        error("EvalError"),
        error("ReferenceError"),
        error("SyntaxError"),
        error("URIError"),
        error("AggregateError"),
        ("Buffer", namespace("Buffer", None, super::web::buffer())),
        empty("URL"),
        empty("URLSearchParams"),
        empty("Set"),
        empty("Map"),
        ("structuredClone", Value::pure("structuredClone", |arguments| deep_copy(&argument(arguments, 0)))),
        empty("WeakSet"),
        empty("WeakMap"),
        empty("Proxy"),
        empty("Function"),
        ("BigInt", namespace("BigInt", Some(Value::pure("BigInt", Big::from)), Vec::new())),
        ("Symbol", namespace("Symbol", Some(symbol), symbols)),
        empty("RegExp"),
    ]
    .into_iter()
    .chain(super::timers::members())
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_times_like_javascript() {}

    #[test]
    fn writes_durations_like_node() {
        for (milliseconds, written) in [
            (0.0, "0ms"),
            (0.133, "0.133ms"),
            (100.0, "100ms"),
            (999.9996, "1000ms"),
            (1234.5, "1.234s"),
            (60_000.0, "1:00.000 (m:ss.mmm)"),
            (62_345.6, "1:02.346 (m:ss.mmm)"),
            (3_723_004.2, "1:02:03.004 (h:mm:ss.mmm)"),
        ] {
            assert_eq!(duration(Duration::from_secs_f64(milliseconds / 1000.0)), written);
        }
    }

    #[test]
    fn reads_numbers_at_the_start_of_a_text() {
        assert_eq!(leading_number("12px", "+-"), 12.0);
        assert_eq!(leading_number(" 1.5e", "+-.eE"), 1.5);
        assert!(leading_number("x1", "+-").is_nan());
    }
}
