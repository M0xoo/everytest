//! What JavaScript itself brings along: methods of texts and lists, and global names.

use std::{
    cell::{Cell, RefCell},
    cmp::Ordering,
    collections::HashMap,
    ops::Range,
    rc::Rc,
    sync::Arc,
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
    value::{Fields, Flow, Host, List, Local, Native, Place, Promise, Regex, Stop, Thrown, Value, is_space, miss},
    web::{Address, Bytes, Query},
};
use crate::processors;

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
    "compare",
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
    "findLastIndex",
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
    "search",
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
    let mut names =
        source.split("(?<").skip(1).filter(|rest| !rest.starts_with(['=', '!'])).filter_map(|rest| rest.split('>').next());
    let mut seen = Vec::new();
    if names.any(|name| {
        seen.contains(&name) || {
            seen.push(name);
            false
        }
    }) {
        return Err(Stop::gap("a regular expression with two groups of one name"));
    }
    // Some take these for the start and the end of the text, which JavaScript does not know.
    if flags.contains(['u', 'v']) && ["\\A", "\\Z", "\\z"].iter().any(|bound| source.contains(bound)) {
        return Err(Stop::gap("such a regular expression"));
    }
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
    if value.type_name() == "bigint" {
        miss("a BigInt instead of a number");
    }
    date::time_of(value).unwrap_or_else(|| value.to_number())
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
    if let Some(items) = live(value) {
        return Ok(items.collect());
    }
    match value {
        Value::Text(text) => Ok(text.chars().map(|character| character.to_string().into()).collect()),
        other if let Some(query) = other.as_host::<Query>() => Ok(query.items()),
        other if let Some(bytes) = other.as_host::<Bytes>() => Ok(bytes.numbers()),
        Value::Object(object) if object.has(ITERATOR) => Err(Stop::gap("going through an object of the project here")),
        other if let Some(generator) = other.as_host::<Generator>() => generator.rest(),
        other if super::bridge::holds_remote(other) => Err(Stop::gap("going through something that lives in Node")),
        other => Err(Stop::type_error(format!("{} is not iterable", other.show()))),
    }
}

pub type Items = Box<dyn Iterator<Item = Value>>;

/// Goes through what may change on the way, as a loop does.
pub fn live(value: &Value) -> Option<Items> {
    if let Value::List(list) = value {
        let list = Rc::clone(list);
        return Some(Box::new((0..).map_while(move |at| list.borrow().get(at).cloned())));
    }
    if let Some(cursor) = value.as_host::<Cursor>() {
        return Some(Box::new(std::iter::from_fn(move || cursor.0.borrow_mut().next())));
    }
    let collection = value.as_host::<Collection>().filter(|collection| !collection.is_weak)?;
    let is_map = collection.is_map;
    Some(Box::new(Walk::over(collection).map(move |(key, value)| if is_map { Value::list([key, value]) } else { key })))
}

/// What goes through things one by one, such as `map.keys()`.
pub struct Cursor(RefCell<std::iter::Fuse<Items>>);

impl Cursor {
    pub fn over(items: impl IntoIterator<Item = Value, IntoIter: 'static>) -> Value {
        let items: Items = Box::new(items.into_iter());
        Value::Host(Rc::new(Self(RefCell::new(items.fuse()))))
    }

    fn rest(&self) -> Vec<Value> {
        self.0.borrow_mut().by_ref().collect()
    }
}

impl Host for Cursor {
    fn kind(&self) -> &'static str {
        "Iterator"
    }

    fn call(self: Rc<Self>, world: Rc<World>, method: Name, arguments: Vec<Value>) -> Local<Flow<Value>> {
        Box::pin(async move {
            if *method == *"next" {
                let next = self.0.borrow_mut().next();
                let fields = [("done", next.is_none().into()), ("value", next.unwrap_or_default())];
                return Ok(Value::object(fields.into_iter().map(|(name, value)| (Name::from(name), value)).collect()));
            }
            let rest = Value::list(self.rest());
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
        (Value::Text(text), _) if let Some(at) = index(&name.into()) => {
            if at < units(text) {
                cut(text, at, at + 1)?
            } else {
                Value::Undefined
            }
        }
        (Value::Regex(regex), "lastIndex") => regex.last.get().into(),
        (Value::Regex(regex), "global") => regex.is_global().into(),
        (Value::Regex(regex), "ignoreCase") => regex.flags.contains('i').into(),
        (Value::Regex(regex), "multiline") => regex.flags.contains('m').into(),
        (Value::Regex(regex), "sticky") => regex.flags.contains('y').into(),
        (Value::Regex(regex), "unicode") => regex.flags.contains('u').into(),
        (Value::Regex(regex), "dotAll") => regex.flags.contains('s').into(),
        (Value::List(list), "length") => list.borrow().len().into(),
        (Value::List(list), _) if let Some(at) = index(&name.into()) => list.borrow().get(at).cloned().unwrap_or_default(),
        (Value::List(list), name) if list.members.borrow().contains_key(name) => list.members.borrow()[name].clone(),
        (Value::Regex(regex), "source") => Value::Text(Arc::clone(&regex.source)),
        (Value::Regex(regex), "flags") => Value::Text(Arc::clone(&regex.flags)),
        (Value::Error(error), "message") => error.message.as_str().into(),
        (Value::Error(error), "name") => Value::Text(Arc::clone(&error.name)),
        (Value::Error(error), name) if error.members.borrow().contains_key(name) => error.members.borrow()[name].clone(),
        (Value::Error(error), "stack") => {
            let place = error.at.as_ref();
            let place = place
                .map(|Place { file, position }| format!("\n    at {}:{}:{}", file.display(), position.line, position.column));
            format!("{}{}", object.to_text(), place.unwrap_or_default()).into()
        }
        // JavaScript names it after the variable or the field it is given to.
        (Value::Class(class), "name") if class.class.name.is_empty() => {
            return Err(Stop::gap("the name of a class without one"));
        }
        (Value::Class(class), "name") => Value::Text(Arc::clone(&class.class.name)),
        (Value::Class(class), _) => {
            let mut class = Some(class);
            while let Some(here) = class {
                if let Some(value) = here.statics.fields.borrow().get(name) {
                    return Ok(value.clone());
                }
                class = here.parent.as_ref();
            }
            if matches!(name, "apply" | "bind" | "call" | "length" | "prototype") || super::interpret::is_of_objects(name) {
                return Err(Stop::gap(format_args!("reading {name} of a class")));
            }
            Value::Undefined
        }
        (Value::Host(host), _) if let Some(value) = host.get(name) => value,
        (Value::Function(closure), "name") if let Some(name) = &closure.function.name => Value::Text(Arc::clone(name)),
        (Value::Native(native), name) if native.members.contains_key(name) => native.members[name].clone(),
        // Names of its own that a test gives to one of these are kept above, and all else is not there in JavaScript.
        (_, name) if is_of_javascript(object, name) => {
            return Err(Stop::gap(format_args!("reading {name} of a {}", object.type_name())));
        }
        _ => Value::Undefined,
    })
}

pub fn argument(arguments: &[Value], at: usize) -> Value {
    arguments.get(at).cloned().unwrap_or_default()
}

/// Whether JavaScript itself may have the member `name` in such a value.
fn is_of_javascript(object: &Value, name: &str) -> bool {
    let known = match object {
        Value::Native(_) => return true,
        Value::Undefined | Value::Null | Value::Bool(_) => &[][..],
        Value::Number(_) => OF_NUMBERS,
        Value::Text(_) => OF_TEXTS,
        Value::List(_) => OF_LISTS,
        Value::Regex(_) => OF_PATTERNS,
        Value::Function(_) => OF_FUNCTIONS,
        _ => METHODS,
    };
    known.contains(&name) || name == "stack" || name.starts_with(SYMBOL) || super::interpret::is_of_objects(name)
}

const OF_NUMBERS: &[&str] = &["toExponential", "toFixed", "toPrecision"];
const OF_TEXTS: &[&str] = &[
    "anchor",
    "at",
    "big",
    "blink",
    "bold",
    "charAt",
    "charCodeAt",
    "codePointAt",
    "concat",
    "endsWith",
    "fixed",
    "fontcolor",
    "fontsize",
    "includes",
    "indexOf",
    "isWellFormed",
    "italics",
    "lastIndexOf",
    "link",
    "localeCompare",
    "match",
    "matchAll",
    "normalize",
    "padEnd",
    "padStart",
    "repeat",
    "replace",
    "replaceAll",
    "search",
    "slice",
    "small",
    "split",
    "startsWith",
    "strike",
    "sub",
    "substr",
    "substring",
    "sup",
    "toLocaleLowerCase",
    "toLocaleUpperCase",
    "toLowerCase",
    "toUpperCase",
    "toWellFormed",
    "trim",
    "trimEnd",
    "trimLeft",
    "trimRight",
    "trimStart",
];
const OF_LISTS: &[&str] = &[
    "at",
    "concat",
    "copyWithin",
    "entries",
    "every",
    "fill",
    "filter",
    "find",
    "findIndex",
    "findLast",
    "findLastIndex",
    "flat",
    "flatMap",
    "forEach",
    "includes",
    "indexOf",
    "join",
    "keys",
    "lastIndexOf",
    "map",
    "pop",
    "push",
    "reduce",
    "reduceRight",
    "reverse",
    "shift",
    "slice",
    "some",
    "sort",
    "splice",
    "toReversed",
    "toSorted",
    "toSpliced",
    "unshift",
    "values",
    "with",
];
const OF_PATTERNS: &[&str] = &[
    "compile",
    "dotAll",
    "exec",
    "flags",
    "global",
    "hasIndices",
    "ignoreCase",
    "multiline",
    "source",
    "sticky",
    "test",
    "unicode",
    "unicodeSets",
];
const OF_FUNCTIONS: &[&str] = &["apply", "arguments", "bind", "call", "caller", "length", "name", "prototype"];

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

/// `value` as a whole number, which may be infinite.
fn whole(value: &Value) -> f64 {
    let number = to_number(value).trunc();
    if number.is_nan() { 0.0 } else { number }
}

/// `text` from one place to another, which count UTF-16 as in JavaScript.
fn cut(text: &str, from: usize, to: usize) -> Flow<Value> {
    if text.is_ascii() {
        return Ok(text[from.min(text.len())..to.clamp(from.min(text.len()), text.len())].into());
    }
    let mut at = 0;
    let mut bounds = [None; 2];
    for (byte, character) in text.char_indices().chain([(text.len(), '\0')]) {
        for (bound, place) in bounds.iter_mut().zip([from, to]) {
            if at == place || byte == text.len() && at < place {
                *bound = Some(byte);
            }
        }
        at += character.len_utf16();
    }
    let [Some(from), Some(to)] = bounds else { return Err(Stop::gap("half of a character")) };
    Ok(text[from..to.max(from)].into())
}

/// How long `text` is in JavaScript.
fn units(text: &str) -> usize {
    if text.is_ascii() { text.len() } else { text.encode_utf16().count() }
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

/// `text.split(regex)`
fn split_by(text: &str, regex: &Regex) -> Flow<Vec<Value>> {
    let part = |range: Option<Range<usize>>| range.and_then(|range| text.get(range)).map_or(Value::Undefined, Value::from);
    if regex.is_split(text, 0) {
        return Err(Stop::gap("a regular expression without the flag \"u\" for this text"));
    }
    let find = |from: usize| regex.compiled().find_from(text, from).next();
    if text.is_empty() {
        return Ok(if find(0).is_some() { Vec::new() } else { vec![text.into()] });
    }
    let (mut parts, mut from, mut look) = (Vec::new(), 0, 0);
    while look < text.len()
        && let Some(found) = find(look)
        && found.start() < text.len()
    {
        if found.end() == from {
            let next = text[look..].chars().next().map_or(1, char::len_utf8);
            if next == 4 && !regex.flags.contains(['u', 'v']) {
                return Err(Stop::gap("half of a character"));
            }
            look += next;
            continue;
        }
        parts.push(text[from..found.start()].into());
        parts.extend((1..=found.captures.len()).map(|group| part(found.group(group))));
        from = found.end();
        look = from;
    }
    parts.push(text[from..].into());
    Ok(parts)
}

/// Which text comes first where people read English, for what every keyboard has.
fn in_order(a: &str, b: &str) -> Option<Ordering> {
    a.chars().chain(b.chars()).all(|character| rank(character).is_some()).then(|| by_name(a, b))
}

/// The same for any text. What not every keyboard has comes last.
pub fn by_name(a: &str, b: &str) -> Ordering {
    let ranks =
        |text: &str| text.chars().map(|character| rank(character).unwrap_or(1000 + u32::from(character))).collect::<Vec<_>>();
    // Small letters come first.
    let case = |text: &str| text.chars().map(|character| character.is_ascii_uppercase()).collect::<Vec<_>>();
    ranks(a).cmp(&ranks(b)).then_with(|| case(a).cmp(&case(b)))
}

fn rank(character: char) -> Option<u32> {
    const SIGNS: &str = "_-,;:!?.'\"()[]{}@*/\\&#%`^+<=>|~$0123456789";
    match character {
        ' ' => Some(0),
        'a'..='z' | 'A'..='Z' => Some(100 + u32::from(character.to_ascii_lowercase())),
        _ => SIGNS.find(character).and_then(|at| u32::try_from(at + 1).ok()),
    }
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

/// A number in another base, with as many digits after the point as tell it from its neighbours.
#[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "digits are small")]
fn in_radix(number: f64, radix: u32) -> String {
    if radix == 10 || !number.is_finite() {
        return super::value::number_to_text(number);
    }
    let base = f64::from(radix);
    let digit = |value: u32| char::from_digit(value, radix).unwrap_or('0');
    let value = number.abs();
    let (mut whole, mut part) = (value.trunc(), value.fract());
    let mut near = (0.5 * (value.next_up() - value)).max(f64::from_bits(1));
    let mut after: Vec<u32> = Vec::new();
    while part >= near {
        part *= base;
        near *= base;
        let next = part as u32;
        after.push(next);
        part -= f64::from(next);
        if (part > 0.5 || part == 0.5 && next % 2 == 1) && part + near > 1.0 {
            // It is nearer to the next one.
            while after.pop_if(|last| *last + 1 == radix).is_some() {}
            match after.last_mut() {
                Some(last) => *last += 1,
                None => whole += 1.0,
            }
            break;
        }
    }
    let mut before = Vec::new();
    while whole >= 9_007_199_254_740_992.0 {
        whole /= base;
        before.push('0');
    }
    loop {
        let rest = whole % base;
        before.push(digit(rest as u32));
        whole = (whole - rest) / base;
        if whole <= 0.0 {
            break;
        }
    }
    let sign = (number < 0.0).then_some('-');
    let point = (!after.is_empty()).then_some('.');
    sign.into_iter().chain(before.into_iter().rev()).chain(point).chain(after.into_iter().map(digit)).collect()
}

/// `number.toFixed(places)`, where a half goes up.
fn fixed(number: f64, places: &Value) -> Flow<String> {
    let places = whole(places);
    if !(0.0..=100.0).contains(&places) {
        return Err(Stop::named("RangeError", "toFixed() digits argument must be between 0 and 100"));
    }
    if number.abs() >= 1e21 || number.is_nan() {
        return Ok(super::value::number_to_text(number));
    }
    let places = position(&places.into(), 100, 0);
    // No number has more digits than these.
    let all = format!("{:.1100}", number.abs());
    let (kept, rest) = all.split_at(all.find('.').unwrap_or(all.len()) + 1 + places);
    let mut digits: Vec<u8> = kept.bytes().collect();
    if rest.as_bytes()[0] >= b'5' {
        let mut at = digits.len();
        loop {
            if at == 0 {
                digits.insert(0, b'1');
                break;
            }
            at -= 1;
            match digits[at] {
                b'.' => {}
                b'9' => digits[at] = b'0',
                _ => {
                    digits[at] += 1;
                    break;
                }
            }
        }
    }
    let text = String::from_utf8_lossy(&digits);
    Ok(format!("{}{}", if number < 0.0 { "-" } else { "" }, text.trim_end_matches('.')))
}

/// `structuredClone(value)`
fn copy(arguments: &[Value]) -> Flow<Value> {
    let value = argument(arguments, 0);
    if is_circular(&value, &mut Vec::new()) {
        return Err(Stop::gap("copying what holds itself"));
    }
    deep_copy(&value)
}

/// Whether `value` holds itself, or what it is in, which `inside` has.
fn is_circular(value: &Value, inside: &mut Vec<*const ()>) -> bool {
    let (at, parts): (*const (), Vec<Value>) = match value {
        Value::List(list) => (Rc::as_ptr(list).cast(), list.borrow().clone()),
        Value::Object(object) => (Rc::as_ptr(object).cast(), object.fields.borrow().values().cloned().collect()),
        _ => return false,
    };
    if inside.contains(&at) || inside.len() > 500 {
        return true;
    }
    inside.push(at);
    let is_it = parts.iter().any(|part| is_circular(part, inside));
    inside.pop();
    is_it
}

fn deep_copy(value: &Value) -> Flow<Value> {
    Ok(match value {
        Value::List(list) => Value::list(list.borrow().iter().map(deep_copy).collect::<Flow<Vec<_>>>()?),
        Value::Object(object) => {
            let fields = object.shown().into_iter();
            Value::object(fields.map(|(name, value)| Ok((name, deep_copy(&value)?))).collect::<Flow<Fields>>()?)
        }
        other if let Some(collection) = other.as_host::<Collection>() => {
            let entries = collection.entries.borrow();
            let entries = entries.iter().flatten().map(|(key, value)| Ok((deep_copy(key)?, deep_copy(value)?)));
            let entries = entries.collect::<Flow<Vec<_>>>()?;
            Value::Host(Rc::new(Collection { is_map: collection.is_map, ..Collection::map(entries) }))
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
            "test" => Some((!first_match(regex, &to_text(&argument(&arguments, 0)))?.is_nothing()).into()),
            "exec" => Some(first_match(regex, &to_text(&argument(&arguments, 0)))?),
            _ => None,
        },
        Value::Number(number) => match name {
            "toFixed" => Some(fixed(*number, &argument(&arguments, 0))?.into()),
            "toString" if matches!(argument(&arguments, 0), Value::Undefined) => Some(object.to_text().into()),
            "toString" => match u32::try_from(position(&arguments[0], 37, 10)) {
                Ok(radix @ 2..=36) => Some(in_radix(*number, radix).into()),
                _ => return Err(Stop::named("RangeError", "toString() radix must be between 2 and 36")),
            },
            "toLocaleString" => Some(grouped(*number, &arguments)?.into()),
            _ => None,
        },
        Value::Object(fields) if name == "hasOwnProperty" && !fields.has_accessors() => {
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

/// What `regex` finds in `text`, from `lastIndex` on if it has a flag for that.
fn first_match(regex: &Regex, text: &str) -> Flow<Value> {
    let is_sticky = regex.flags.contains('y');
    let goes_on = is_sticky || regex.is_global();
    let from = if goes_on { byte_at(text, regex.last.get())? } else { Some(0) };
    let found = from.and_then(|from| {
        let found = regex.compiled().find_from(text, from).next()?;
        (!is_sticky || found.start() == from).then_some(found)
    });
    if goes_on {
        regex.last.set(found.as_ref().map_or(0, |found| units(&text[..found.end()])));
    }
    if regex.flags.contains('d') && found.is_some() {
        return Err(Stop::gap("the flag \"d\""));
    }
    Ok(found.map_or(Value::Null, |found| matched(&found, text)))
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

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    reason = "checked to be in the text"
)]
async fn text_method(world: &Rc<World>, text: &str, name: &str, arguments: &[Value]) -> Flow<Option<Value>> {
    /// What a text can have at most, as in Node.
    const MOST: f64 = 536_870_888.0;
    let first = argument(arguments, 0);
    let too_long = || Stop::named("RangeError", "Invalid string length");
    let length = units(text);
    let inside = |at: f64| (0.0..length as f64).contains(&at).then_some(at as usize);
    let place =
        |found: Option<usize>| -> Value { found.map_or(Value::Number(-1.0), |at| text[..at].encode_utf16().count().into()) };
    Ok(Some(match name {
        "includes" | "startsWith" | "endsWith" if matches!(first, Value::Regex(_)) => {
            let message = format!("First argument to String.prototype.{name} must not be a regular expression");
            return Err(Stop::type_error(message));
        }
        "includes" | "startsWith" | "endsWith" | "indexOf" | "lastIndexOf" if arguments.len() > 1 => {
            look_from(text, name, &to_text(&first), &arguments[1])
        }
        "includes" => text.contains(&to_text(&first)).into(),
        "startsWith" => text.starts_with(&to_text(&first)).into(),
        "endsWith" => text.ends_with(&to_text(&first)).into(),
        "indexOf" => place(text.find(&to_text(&first))),
        "lastIndexOf" => place(text.rfind(&to_text(&first))),
        "toLocaleLowerCase" | "toLocaleUpperCase" if !matches!(first, Value::Undefined) => {
            return Err(Stop::gap(format_args!("{name}() with a language")));
        }
        "toLowerCase" | "toLocaleLowerCase" => text.to_lowercase().into(),
        "toUpperCase" | "toLocaleUpperCase" => text.to_uppercase().into(),
        "trim" => text.trim_matches(is_space).into(),
        "trimStart" => text.trim_start_matches(is_space).into(),
        "trimEnd" => text.trim_end_matches(is_space).into(),
        "repeat" => {
            let times = whole(&first);
            if !(0.0..f64::INFINITY).contains(&times) {
                return Err(Stop::named("RangeError", format!("Invalid count value: {}", to_text(&first))));
            }
            if times * length as f64 > MOST {
                return Err(too_long());
            }
            if text.is_empty() { "".into() } else { text.repeat(times as usize).into() }
        }
        "concat" => arguments.iter().fold(text.to_owned(), |whole, more| whole + &to_text(more)).into(),
        "at" => {
            let at = whole(&first);
            match inside(if at < 0.0 { at + length as f64 } else { at }) {
                Some(at) => cut(text, at, at + 1)?,
                None => Value::Undefined,
            }
        }
        "charAt" => match inside(whole(&first)) {
            Some(at) => cut(text, at, at + 1)?,
            None => "".into(),
        },
        "charCodeAt" => inside(whole(&first)).and_then(|at| text.encode_utf16().nth(at)).map_or(f64::NAN, f64::from).into(),
        "slice" => cut(text, position(&first, length, 0), position(&argument(arguments, 1), length, length))?,
        "substring" => {
            let bound = |value: Value, missing: usize| match value {
                Value::Undefined => missing,
                other => whole(&other).clamp(0.0, length as f64) as usize,
            };
            let (from, to) = (bound(first, 0), bound(argument(arguments, 1), length));
            cut(text, from.min(to), from.max(to))?
        }
        "padStart" | "padEnd" => {
            let missing = whole(&first) - length as f64;
            let filler = match argument(arguments, 1) {
                Value::Undefined => " ".to_owned(),
                other => to_text(&other),
            };
            if missing <= 0.0 || filler.is_empty() {
                return Ok(Some(text.into()));
            }
            if missing + length as f64 > MOST {
                return Err(too_long());
            }
            let missing = missing as usize;
            let padding = to_text(&cut(&filler.repeat(missing.div_ceil(units(&filler))), 0, missing)?);
            if name == "padStart" { padding + text } else { text.to_owned() + &padding }.into()
        }
        "split" => {
            let limit = match argument(arguments, 1) {
                Value::Undefined => u32::MAX,
                other => bits(&other).cast_unsigned(),
            };
            let parts: Vec<Value> = match &first {
                Value::Undefined => vec![text.into()],
                Value::Regex(regex) => split_by(text, regex)?,
                other if to_text(other).is_empty() => {
                    if text.chars().any(|character| character.len_utf16() > 1) {
                        return Err(Stop::gap("half of a character"));
                    }
                    text.chars().map(|character| character.to_string().into()).collect()
                }
                other => text.split(&to_text(other)).map(Value::from).collect(),
            };
            Value::list(parts.into_iter().take(limit as usize))
        }
        "match" => {
            let Value::Regex(regex) = &first else { return Err(Stop::gap("match() without a regular expression")) };
            if !regex.is_global() {
                first_match(regex, text)?
            } else {
                regex.last.set(0);
                only_loose(regex, text)?;
                let all: Vec<Value> = regex.compiled().find_iter(text).map(|found| found.as_str(text).into()).collect();
                if all.is_empty() { Value::Null } else { Value::list(all) }
            }
        }
        "matchAll" => {
            let Value::Regex(regex) = &first else { return Err(Stop::gap("matchAll() without a regular expression")) };
            if !regex.is_global() {
                return Err(Stop::type_error("String.prototype.matchAll called with a non-global RegExp argument"));
            }
            only_loose(regex, text)?;
            let from = byte_at(text, regex.last.get())?;
            let found =
                from.map(|from| regex.compiled().find_from(text, from).map(|found| matched(&found, text)).collect::<Vec<_>>());
            Cursor::over(found.unwrap_or_default())
        }
        "search" => {
            let Value::Regex(regex) = &first else { return Err(Stop::gap("search() without a regular expression")) };
            only_loose(regex, text)?;
            regex.compiled().find(text).map_or(Value::Number(-1.0), |found| units(&text[..found.start()]).into())
        }
        "replaceAll" if matches!(&first, Value::Regex(regex) if !regex.is_global()) => {
            return Err(Stop::type_error("replaceAll must be called with a global RegExp"));
        }
        "replace" | "replaceAll" => replace(world, text, &first, &argument(arguments, 1), name == "replaceAll").await?.into(),
        "localeCompare" => {
            let is_plain = arguments.iter().skip(1).all(|more| matches!(more, Value::Undefined));
            match in_order(text, &to_text(&first)).filter(|_| is_plain) {
                Some(ordering) => order(ordering),
                None => return Err(Stop::gap("localeCompare() of these texts, or with a language or options")),
            }
        }
        _ => return Ok(None),
    }))
}

fn order(ordering: Ordering) -> Value {
    f64::from(ordering as i8).into()
}

/// The byte where the place `at` is in `text`, if it is that long.
fn byte_at(text: &str, at: usize) -> Flow<Option<usize>> {
    if at > units(text) { Ok(None) } else { cut(text, 0, at).map(|before| Some(to_text(&before).len())) }
}

/// What is not done as JavaScript does it: with the flag `y` every match starts where the last one ended.
fn only_loose(regex: &Regex, text: &str) -> Flow<()> {
    if regex.flags.contains('y') {
        return Err(Stop::gap("the flag \"y\" here"));
    }
    if regex.is_split(text, 0) { Err(Stop::gap("a regular expression without the flag \"u\" for this text")) } else { Ok(()) }
}

async fn replace(world: &Rc<World>, text: &str, what: &Value, with: &Value, all: bool) -> Flow<String> {
    // What was found: its whole range, the texts of its groups, and those that have a name.
    type Found = (Range<usize>, Vec<Value>, Value);
    let found: Vec<Found> = if let Value::Regex(regex) = what {
        only_loose(regex, text)?;
        if regex.is_global() {
            regex.last.set(0);
        }
        let every = regex.compiled().find_iter(text).map(|found| {
            let Value::List(parts) = matched(&found, text) else { unreachable!("a match is a list") };
            let groups = parts.borrow()[1..].to_vec();
            let named = parts.members.borrow().get("groups").cloned().unwrap_or_default();
            (found.range(), groups, named)
        });
        every.take(if regex.is_global() { usize::MAX } else { 1 }).collect()
    } else {
        let what = to_text(what);
        if all && what.is_empty() && !text.is_ascii() {
            return Err(Stop::gap("half of a character"));
        }
        text.match_indices(&what)
            .take(if all { usize::MAX } else { 1 })
            .map(|(at, _)| (at..at + what.len(), Vec::new(), Value::Undefined))
            .collect()
    };
    let pattern = if with.is_function() { String::new() } else { to_text(with) };
    let mut out = String::new();
    let mut from = 0;
    for (range, groups, named) in found {
        out.push_str(&text[from..range.start]);
        from = range.end;
        if with.is_function() {
            let mut arguments = vec![text[range.clone()].into()];
            arguments.extend(groups);
            arguments.extend([units(&text[..range.start]).into(), text.into()]);
            if !named.is_nothing() {
                arguments.push(named);
            }
            out.push_str(&super::bridge::text(world, &call_and_wait(world, with, arguments).await?).await?);
        } else {
            fill_in(&mut out, &pattern, text, &range, &groups, &named);
        }
    }
    out.push_str(&text[from..]);
    Ok(out)
}

/// Writes what `pattern` says, with `$1` and the like filled in.
fn fill_in(out: &mut String, pattern: &str, text: &str, range: &Range<usize>, groups: &[Value], named: &Value) {
    let mut rest = pattern;
    let mut put = |group: &Value| {
        if !group.is_nothing() {
            out.push_str(&group.to_text());
        }
    };
    while let Some(at) = rest.find('$') {
        put(&rest[..at].into());
        let after = &rest[at + 1..];
        let digits = after.bytes().take(2).take_while(u8::is_ascii_digit).count();
        let group = (1..=digits).rev().find_map(|length| {
            let number: usize = after[..length].parse().ok()?;
            groups.get(number.checked_sub(1)?).map(|group| (group, length))
        });
        let length = match after.chars().next() {
            Some('$') => {
                put(&"$".into());
                1
            }
            Some('&') => {
                put(&text[range.clone()].into());
                1
            }
            Some('`') => {
                put(&text[..range.start].into());
                1
            }
            Some('\'') => {
                put(&text[range.end..].into());
                1
            }
            Some('<') if !named.is_nothing() && after.contains('>') => {
                let end = after.find('>').unwrap_or_default();
                put(&named.field(&after[1..end]));
                end + 1
            }
            _ if let Some((group, length)) = group => {
                put(group);
                length
            }
            _ => {
                put(&"$".into());
                0
            }
        };
        rest = &after[length..];
    }
    put(&rest.into());
}

/// Whether it is a function, or something that lives elsewhere and says so itself.
fn may_be_called(value: &Value) -> bool {
    value.type_name() == "function" || matches!(value, Value::Host(_)) && value.type_name() == "object"
}

async fn list_method(world: &Rc<World>, object: &Value, list: &Rc<List>, name: &str, arguments: &[Value]) -> Flow<Option<Value>> {
    let first = argument(arguments, 0);
    let length = list.borrow().len();
    let given = list.borrow().clone();
    if matches!(
        name,
        "every"
            | "filter"
            | "find"
            | "findIndex"
            | "findLast"
            | "findLastIndex"
            | "flatMap"
            | "forEach"
            | "map"
            | "reduce"
            | "some"
    ) && !may_be_called(&first)
    {
        return Err(Stop::type_error(format!("{} is not a function", first.show())));
    }
    const GO_THROUGH_GAPS: &[&str] = &[
        "at",
        "entries",
        "fill",
        "find",
        "findIndex",
        "findLast",
        "findLastIndex",
        "includes",
        "join",
        "keys",
        "pop",
        "push",
        "shift",
        "toString",
        "values",
    ];
    if list.has_gaps.get() && !GO_THROUGH_GAPS.contains(&name) {
        return Err(Stop::gap(format_args!("{name}() of a list with empty places")));
    }
    let this = arguments.get(1);
    let ask = async |index: usize, item: &Value| {
        call(world, &first, this.cloned(), vec![item.clone(), index.into(), object.clone()]).await
    };
    // Functions may change the list on the way, and then get what is there now.
    let now = |index: usize| list.borrow().get(index).cloned();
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
            let count = match arguments {
                [] => 0,
                [_] => length,
                [_, count, ..] => position(&whole(count).max(0.0).into(), length, 0),
            };
            let to = from.saturating_add(count).min(length);
            Value::list(list.borrow_mut().splice(from..to, arguments.iter().skip(2).cloned()).collect::<Vec<_>>())
        }
        "slice" => {
            let (from, to) = (position(&first, length, 0), position(&argument(arguments, 1), length, length));
            Value::list(given.into_iter().take(to).skip(from))
        }
        "at" => {
            let at = whole(&first);
            let at = if at < 0.0 { at + given.len() as f64 } else { at };
            index(&at.into()).and_then(|at| given.get(at)).cloned().unwrap_or_default()
        }
        "concat" => {
            let mut all = given;
            for more in arguments {
                if matches!(more, Value::List(more) if more.has_gaps.get()) {
                    return Err(Stop::gap("concat() of a list with empty places"));
                }
                if let Value::List(more) = more { all.extend(more.borrow().iter().cloned()) } else { all.push(more.clone()) }
            }
            Value::list(all)
        }
        "join" => {
            let separator = if matches!(first, Value::Undefined) { ",".to_owned() } else { to_text(&first) };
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
            if (from, to) == (0, length) {
                list.has_gaps.set(false);
            }
            list.borrow_mut()[from.min(to)..to].fill(first);
            object.clone()
        }
        "keys" => Cursor::over(live(object).into_iter().flatten().enumerate().map(|(index, _)| index.into())),
        "values" => Cursor::over(live(object).into_iter().flatten()),
        "entries" => {
            let items = live(object).into_iter().flatten().enumerate();
            Cursor::over(items.map(|(index, item)| Value::list([index.into(), item])))
        }
        "flat" => {
            const DEEPEST: usize = 1000;
            let depth = if matches!(first, Value::Undefined) { 1 } else { position(&whole(&first).max(0.0).into(), DEEPEST, 1) };
            Value::list(flatten(&given, depth))
        }
        "forEach" => {
            for index in 0..length {
                if let Some(item) = now(index) {
                    ask(index, &item).await?;
                }
            }
            Value::Undefined
        }
        "map" | "flatMap" => {
            let mut mapped = Vec::with_capacity(length);
            for index in 0..length {
                match now(index) {
                    Some(item) => mapped.push(ask(index, &item).await?),
                    None if name == "map" => return Err(Stop::gap("map() of a list that gets shorter")),
                    None => {}
                }
            }
            Value::list(if name == "map" { mapped } else { flatten(&mapped, 1) })
        }
        "filter" => {
            let mut kept = Vec::new();
            for index in 0..length {
                if let Some(item) = now(index)
                    && ask(index, &item).await?.is_true()
                {
                    kept.push(item);
                }
            }
            Value::list(kept)
        }
        "find" | "findIndex" | "some" | "every" => {
            let wanted = name != "every";
            let mut found = None;
            for index in 0..length {
                let item = match now(index) {
                    None if matches!(name, "some" | "every") => continue,
                    item => item.unwrap_or_default(),
                };
                if ask(index, &item).await?.is_true() == wanted {
                    found = Some((index, item));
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
        "findLast" | "findLastIndex" => {
            for index in (0..length).rev() {
                let item = now(index).unwrap_or_default();
                if ask(index, &item).await?.is_true() {
                    return Ok(Some(if name == "findLast" { item } else { index.into() }));
                }
            }
            if name == "findLast" { Value::Undefined } else { Value::Number(-1.0) }
        }
        "reduce" => {
            let mut items = (0..length).filter_map(|index| now(index).map(|item| (index, item)));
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
    if !compare.is_function() && !matches!(compare, Value::Undefined) {
        return Err(Stop::type_error("The comparison function must be either a function or undefined"));
    }
    // What is undefined comes last, and nobody is asked about it.
    let (items, nothing): (Vec<_>, Vec<_>) = items.into_iter().partition(|item| !matches!(item, Value::Undefined));
    let mut sorted: Vec<Value> = Vec::with_capacity(items.len() + nothing.len());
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
    sorted.extend(nothing);
    Ok(sorted)
}

async fn promise_method(world: &Rc<World>, promise: &Rc<Promise>, name: &str, arguments: Vec<Value>) -> Flow<Value> {
    let (world, promise, name) = (Rc::clone(world), Rc::clone(promise), Name::from(name));
    if !matches!(&*name, "then" | "catch" | "finally") {
        return Err(Stop::missing(&name));
    }
    let begun = Rc::clone(&world);
    let work = async move {
        let outcome = super::interpret::finish(&world, Value::Promise(promise)).await;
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
    /// Those taken out leave a gap while somebody goes through them.
    entries: RefCell<Vec<Option<(Value, Value)>>>,
    walks: Cell<usize>,
}

/// Goes through a collection that may change on the way.
struct Walk(Rc<Collection>, usize);

impl Walk {
    fn over(collection: Rc<Collection>) -> Self {
        collection.walks.set(collection.walks.get() + 1);
        Self(collection, 0)
    }
}

impl Iterator for Walk {
    type Item = (Value, Value);

    fn next(&mut self) -> Option<Self::Item> {
        let entries = self.0.entries.borrow();
        let (at, entry) = entries.iter().enumerate().skip(self.1).find_map(|(at, entry)| Some((at, entry.clone()?)))?;
        self.1 = at + 1;
        Some(entry)
    }
}

impl Drop for Walk {
    fn drop(&mut self) {
        self.0.walks.set(self.0.walks.get() - 1);
        self.0.tidy();
    }
}

impl Collection {
    /// An empty one.
    pub fn value(is_map: bool) -> Value {
        Value::Host(Rc::new(Self { is_map, ..Self::map(Vec::new()) }))
    }

    /// The name of its class, unless it is a weak one.
    pub fn named(&self) -> Option<&'static str> {
        (!self.is_weak).then_some(if self.is_map { "map" } else { "set" })
    }

    /// Its items one after the other, with each key before its value.
    pub fn parts(&self) -> Vec<Value> {
        let entries = self.entries.borrow();
        entries.iter().flatten().flat_map(|(key, value)| [Some(key), self.is_map.then_some(value)]).flatten().cloned().collect()
    }

    /// Has it hold what `parts` answered for another one.
    pub fn set_parts(&self, parts: &[Value]) {
        let entry = |part: &[Value]| Some((part[0].clone(), part[part.len() - 1].clone()));
        *self.entries.borrow_mut() = parts.chunks(if self.is_map { 2 } else { 1 }).map(entry).collect();
    }

    fn tidy(&self) {
        if self.walks.get() == 0 {
            self.entries.borrow_mut().retain(Option::is_some);
        }
    }

    /// A `Map`.
    pub fn map(entries: Vec<(Value, Value)>) -> Self {
        let entries = entries.into_iter().map(Some).collect();
        Self { is_map: true, is_weak: false, entries: RefCell::new(entries), walks: Cell::default() }
    }

    fn items(&self) -> Vec<Value> {
        let entries = self.entries.borrow();
        let entries = entries.iter().flatten();
        entries.map(|(key, value)| if self.is_map { Value::list([key.clone(), value.clone()]) } else { key.clone() }).collect()
    }

    /// There is one zero.
    fn key(&self, key: Value) -> Flow<Value> {
        let is_shared = key.as_host::<Symbol>().is_some_and(|symbol| symbol.is_shared());
        let is_held = matches!(key.type_name(), "object" | "function" | "symbol") && !is_shared && !matches!(key, Value::Null);
        if self.is_weak && !is_held {
            return Err(Stop::type_error(format!(
                "Invalid value used in {}",
                if self.is_map { "weak map key" } else { "weak set" }
            )));
        }
        Ok(if matches!(key, Value::Number(0.0)) { 0.0.into() } else { key })
    }

    fn put(&self, key: Value, value: Value) -> Flow<()> {
        let key = self.key(key)?;
        let mut entries = self.entries.borrow_mut();
        match entries.iter_mut().flatten().find(|(known, _)| known.is_identical(&key)) {
            Some(entry) => entry.1 = value,
            None => entries.push(Some((key, value))),
        }
        Ok(())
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
        (name == "size" && !self.is_weak).then(|| self.entries.borrow().iter().flatten().count().into())
    }
    fn call(self: Rc<Self>, world: Rc<World>, method: Name, arguments: Vec<Value>) -> Local<Flow<Value>> {
        Box::pin(async move {
            let key = match argument(&arguments, 0) {
                Value::Number(0.0) => 0.0.into(),
                other => other,
            };
            let is_it = |entry: &Option<(Value, Value)>| entry.as_ref().is_some_and(|(known, _)| known.is_identical(&key));
            let found = self.entries.borrow().iter().position(is_it);
            let walk = || Walk::over(Rc::clone(&self));
            Ok(match (&*method, self.is_map) {
                ("has", _) => found.is_some().into(),
                ("get", true) => {
                    found.and_then(|at| self.entries.borrow()[at].clone()).map_or(Value::Undefined, |(_, value)| value)
                }
                ("add", false) => {
                    self.put(key.clone(), key)?;
                    Value::Host(self)
                }
                ("set", true) => {
                    self.put(key, argument(&arguments, 1))?;
                    Value::Host(self)
                }
                ("delete", _) => {
                    if let Some(at) = found {
                        self.entries.borrow_mut()[at] = None;
                        self.tidy();
                    }
                    found.is_some().into()
                }
                ("clear" | "entries" | "forEach" | "keys" | "values", _) if self.is_weak => return Err(Stop::missing(&method)),
                ("clear", _) => {
                    self.entries.borrow_mut().fill(None);
                    self.tidy();
                    Value::Undefined
                }
                ("keys", _) => Cursor::over(walk().map(|(key, _)| key)),
                ("values", _) => Cursor::over(walk().map(|(_, value)| value)),
                ("entries", _) => Cursor::over(walk().map(|(key, value)| Value::list([key, value]))),
                ("forEach", _) => {
                    let work = argument(&arguments, 0);
                    if !may_be_called(&work) {
                        return Err(Stop::type_error(format!("{} is not a function", work.show())));
                    }
                    let this = Value::Host(Rc::clone(&self) as Rc<dyn Host>);
                    for (key, value) in walk() {
                        call(&world, &work, arguments.get(1).cloned(), vec![value, key, this.clone()]).await?;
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
            let options = argument(&arguments, 1);
            if matches!(options, Value::Host(_)) {
                return Err(Stop::gap("an error with such options"));
            }
            if let (Value::Error(error), Value::Object(options)) = (&error, options)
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
            let collection = Collection {
                is_map: class.ends_with("Map"),
                is_weak: class.starts_with("Weak"),
                entries: RefCell::default(),
                walks: Cell::default(),
            };
            if !first.is_nothing() {
                let mut steps = Steps::over(world, first).await?;
                while let Some(item) = steps.next(world).await? {
                    let put = match &item {
                        _ if !collection.is_map => collection.put(item.clone(), item),
                        Value::List(pair) => {
                            let pair = pair.borrow();
                            collection.put(argument(&pair, 0), argument(&pair, 1))
                        }
                        Value::Object(_) | Value::Host(_) => Err(Stop::gap("an entry that is no list")),
                        _ => Err(Stop::type_error(format!("Iterator value {} is not an entry object", item.show()))),
                    };
                    if put.is_err() {
                        return steps.close_after(world, put).await.map(|()| Value::Undefined);
                    }
                }
            }
            Value::Host(Rc::new(collection))
        }
        "URL" => Address::value(Address::parse(&first, &argument(&arguments, 1))?),
        "URLSearchParams" => Query::value(Query::read(&first)?),
        "RegExp" => match first {
            Value::Regex(other) => {
                let flags = argument(&arguments, 1);
                let flags = if let Value::Undefined = flags { Arc::clone(&other.flags) } else { flags.to_text().into() };
                regex(Arc::clone(&other.source), flags)?
            }
            other => {
                let flags = argument(&arguments, 1);
                let written = |value: &Value| if let Value::Undefined = value { "".into() } else { value.to_text().into() };
                regex(written(&other), written(&flags))?
            }
        },
        "Proxy" => Proxy::value(first, argument(&arguments, 1)),
        "Promise" => promises::construct(world, &first).await?,
        other => return Err(Stop::gap(format_args!("`new {other}()`"))),
    })
}

/// How long a list can be here.
pub const MOST_ITEMS: usize = 10_000_000;

/// `Array(3)` has three places, and `Array(1, 2)` these two items.
fn array(arguments: &[Value]) -> Flow<Value> {
    let [Value::Number(length)] = arguments else { return Ok(Value::list(arguments.iter().cloned())) };
    match index(&Value::from(*length)) {
        Some(length) if length <= MOST_ITEMS => {
            let list = Value::list(vec![Value::Undefined; length]);
            if let Value::List(list) = &list {
                list.has_gaps.set(length > 0);
            }
            Ok(list)
        }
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

/// `Math.hypot(…)`, rounded as in Node.
fn hypotenuse(sides: &[f64]) -> f64 {
    if sides.iter().any(|side| side.is_infinite()) {
        return f64::INFINITY;
    }
    if sides.iter().any(|side| side.is_nan()) {
        return f64::NAN;
    }
    let longest = sides.iter().fold(0.0, |longest: f64, side| longest.max(side.abs()));
    if longest == 0.0 {
        return 0.0;
    }
    let (mut sum, mut lost) = (0.0, 0.0);
    for side in sides {
        let part = side.abs() / longest;
        let summand = part * part - lost;
        let preliminary = sum + summand;
        lost = preliminary - sum - summand;
        sum = preliminary;
    }
    sum.sqrt() * longest
}

/// `base ** exponent`, which is not a number where other languages say 1.
pub fn power(base: f64, exponent: f64) -> f64 {
    if exponent.is_nan() || base.abs() == 1.0 && exponent.is_infinite() { f64::NAN } else { base.powf(exponent) }
}

/// A function that takes numbers, or what stands for one.
fn counting(name: &'static str, compute: impl Fn(&[Value]) -> f64 + 'static) -> (&'static str, Value) {
    let body = move |arguments: &[Value]| {
        arguments.iter().try_for_each(|value| only_local(value, "the number"))?;
        Ok(compute(arguments).into())
    };
    (name, Value::pure(name, body))
}

/// `isNaN` and `isFinite`.
fn asking(name: &'static str, is_so: fn(f64) -> bool) -> (&'static str, Value) {
    let body = move |arguments: &[Value]| {
        let value = argument(arguments, 0);
        only_local(&value, "the number")?;
        Ok(is_so(to_number(&value)).into())
    };
    (name, Value::pure(name, body))
}

fn math(name: &'static str, compute: fn(f64) -> f64) -> (&'static str, Value) {
    counting(name, move |arguments| compute(to_number(&argument(arguments, 0))))
}

fn extreme(name: &'static str, start: f64, pick: fn(f64, f64) -> f64) -> (&'static str, Value) {
    // -0 is less than 0.
    let of_zeros = move |a: f64, b: f64| if (pick(1.0, -1.0) > 0.0) == a.is_sign_negative() { b } else { a };
    let pick = move |a: f64, b: f64| match (a, b) {
        _ if a.is_nan() || b.is_nan() => f64::NAN,
        (0.0, 0.0) => of_zeros(a, b),
        _ => pick(a, b),
    };
    counting(name, move |arguments| arguments.iter().map(to_number).fold(start, pick))
}

fn fields_of(value: &Value) -> Flow<Vec<(Value, Value)>> {
    Ok(match value {
        Value::Object(object) if object.has_accessors() => return Err(Stop::gap("the fields of an object with accessors")),
        Value::Object(object) => object.shown().into_iter().map(|(name, value)| (Value::Text(name), value)).collect(),
        Value::Bool(_) | Value::Number(_) => Vec::new(),
        Value::Text(text) if text.is_ascii() => {
            text.chars().enumerate().map(|(index, character)| (index.to_string().into(), character.to_string().into())).collect()
        }
        Value::List(list) if list.has_gaps.get() => return Err(Stop::gap("the fields of a list with empty places")),
        Value::List(list) => {
            list.borrow().iter().enumerate().map(|(index, item)| (index.to_string().into(), item.clone())).collect()
        }
        other if other.is_nothing() => return Err(Stop::type_error("Cannot convert undefined or null to object")),
        other => {
            return Err(Stop::gap(format_args!("the fields of a {}", other.type_name())));
        }
    })
}

/// Rounds halves up, as `Math.round` does.
fn round(value: f64) -> f64 {
    // What is added must not be rounded itself, and what is below zero keeps its sign.
    let floor = value.floor();
    if value - floor >= 0.5 { floor + 1.0 } else { floor }.copysign(value)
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
fn changed(world: Rc<World>, change: Value, holder: Value, key: Name, inner_first: bool, depth: usize) -> Local<Flow<Value>> {
    Box::pin(async move {
        if depth > 500 {
            return Err(Stop::gap("JSON this deep"));
        }
        if let Value::Function(closure) = &change
            && inner_first
            && closure.function.parameters.len() > 2
        {
            return Err(Stop::gap("the source text of JSON"));
        }
        let itself = match &holder {
            Value::List(items) => key.parse::<usize>().ok().and_then(|at| items.borrow().get(at).cloned()).unwrap_or_default(),
            other => other.field(&key),
        };
        let says_its_json = match &itself {
            Value::Object(object) => object.has("toJSON"),
            Value::List(list) => list.members.borrow().contains_key("toJSON"),
            Value::Host(_) => itself.type_name() == "object",
            _ => false,
        };
        if says_its_json && !inner_first {
            return Err(Stop::gap("changing the parts of a value with toJSON()"));
        }
        let own = |value| call(&world, &change, Some(holder.clone()), vec![Value::Text(Arc::clone(&key)), value]);
        let mut value = if inner_first { itself } else { own(itself).await? };
        let part =
            |value: &Value, key: Name| changed(Rc::clone(&world), change.clone(), value.clone(), key, inner_first, depth + 1);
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
                if object.has_accessors() || object.has("toJSON") {
                    return Err(Stop::gap("the JSON of an object with accessors or toJSON()"));
                }
                let mut made = Fields::default();
                for (name, _) in object.shown() {
                    let kept = part(&value, Arc::clone(&name)).await?;
                    if !matches!(kept, Value::Undefined) {
                        made.insert(name, kept);
                    }
                }
                value = Value::object(made);
            }
            Value::Host(_) => return Err(Stop::gap("changing the parts of such a value")),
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
            let mut kept: Vec<Name> = Vec::new();
            for name in names.iter().filter(|name| matches!(name, Value::Text(_) | Value::Number(_))) {
                let name = Name::from(name.to_text());
                if !kept.contains(&name) {
                    kept.push(name);
                }
            }
            Value::object(
                kept.into_iter().filter_map(|name| Some((Arc::clone(&name), only_fields(fields.get(&name)?, names)))).collect(),
            )
        }
        other => other.clone(),
    }
}

/// Says why `value` has no JSON, or none that is written here. `inside` has what it is in.
fn check_for_json(value: &Value, inside: &mut Vec<*const ()>) -> Flow<()> {
    let at: *const () = match value {
        Value::List(list) => Rc::as_ptr(list).cast(),
        Value::Object(object) => Rc::as_ptr(object).cast(),
        Value::Regex(_) => return Err(Stop::gap("the JSON of a regular expression")),
        Value::Error(error) if !error.members.borrow().is_empty() || error.object.is_some() => {
            return Err(Stop::gap("the JSON of an error with members"));
        }
        other if other.as_host::<Proxy>().is_some() => return Err(Stop::gap("the JSON of a Proxy")),
        other if other.type_name() == "bigint" => return Err(Stop::type_error("Do not know how to serialize a BigInt")),
        _ => return Ok(()),
    };
    if inside.contains(&at) {
        return Err(Stop::type_error("Converting circular structure to JSON"));
    }
    if inside.len() > 500 {
        return Err(Stop::gap("JSON this deep"));
    }
    inside.push(at);
    match value {
        Value::List(list) if list.members.borrow().contains_key("toJSON") => {
            return Err(Stop::gap("the JSON of a list with toJSON()"));
        }
        Value::List(list) => list.borrow().iter().try_for_each(|item| check_for_json(item, inside))?,
        Value::Object(object) if object.has_accessors() => return Err(Stop::gap("the JSON of an object with accessors")),
        Value::Object(object) if object.has("toJSON") => return Err(Stop::gap("the JSON of an object with toJSON()")),
        Value::Object(object) => object.shown().iter().try_for_each(|(_, field)| check_for_json(field, inside))?,
        _ => {}
    }
    inside.pop();
    Ok(())
}

/// `value` as text, with `indent` before each line for every level it is at, unless that is empty.
fn stringify(value: &Value, indent: &str, outer: &str) -> Option<String> {
    let inner = format!("{outer}{indent}");
    let around = |[open, close]: [char; 2], parts: Vec<String>| {
        if parts.is_empty() || indent.is_empty() {
            format!("{open}{}{close}", parts.join(","))
        } else {
            format!("{open}\n{inner}{}\n{outer}{close}", parts.join(&format!(",\n{inner}")))
        }
    };
    Some(match value {
        Value::Number(number) if !number.is_finite() => "null".to_owned(),
        Value::Number(number) => super::value::number_to_text(*number),
        Value::List(list) => {
            let items = list.borrow();
            let items = items.iter().map(|item| stringify(item, indent, &inner).unwrap_or_else(|| "null".to_owned()));
            around(['[', ']'], items.collect())
        }
        Value::Object(object) => {
            let colon = if indent.is_empty() { ":" } else { ": " };
            let fields = object.shown();
            let fields = fields.iter().filter_map(|(name, field)| {
                let name = serde_json::Value::from(&**name);
                Some(format!("{name}{colon}{}", stringify(field, indent, &inner)?))
            });
            around(['{', '}'], fields.collect())
        }
        Value::Host(_) => match value.to_json()? {
            json @ (serde_json::Value::Array(_) | serde_json::Value::Object(_)) => {
                stringify(&Value::from_json(&json), indent, outer)?
            }
            json => json.to_string(),
        },
        other => other.to_json()?.to_string(),
    })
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
    let text = text.trim_start_matches(is_space);
    let (sign, digits) = text.strip_prefix('-').map_or((1.0, text.strip_prefix('+').unwrap_or(text)), |digits| (-1.0, digits));
    if digits.starts_with("Infinity") {
        return sign * f64::INFINITY;
    }
    let end = text.find(|character: char| !character.is_ascii_digit() && !allowed.contains(character)).unwrap_or(text.len());
    (0..=end).rev().find_map(|end| text.get(..end)?.parse().ok()).unwrap_or(f64::NAN)
}

/// The largest number up to which every whole number has its own.
const MOST_EXACT: f64 = 9_007_199_254_740_991.0;

fn whole_number(text: &str, base: &Value) -> f64 {
    let text = text.trim_start_matches(is_space);
    let (sign, digits) = match text.strip_prefix('-') {
        Some(rest) => (-1.0, rest),
        None => (1.0, text.strip_prefix('+').unwrap_or(text)),
    };
    let hexadecimal = digits.strip_prefix("0x").or_else(|| digits.strip_prefix("0X"));
    let (base, digits) = match (bits(base), hexadecimal) {
        (0 | 16, Some(digits)) => (16, digits),
        (0, None) => (10, digits),
        (base @ 2..=36, _) => (base.unsigned_abs(), digits),
        _ => return f64::NAN,
    };
    let known = &digits[..digits.find(|digit: char| !digit.is_digit(base)).unwrap_or(digits.len())];
    if base == 10 {
        return known.parse().map_or(f64::NAN, |number: f64| sign * number);
    }
    let digits = known.chars().filter_map(|digit| digit.to_digit(base)).map(f64::from);
    let number = digits.reduce(|number, digit| number * f64::from(base) + digit).map_or(f64::NAN, |number| sign * number);
    if number.abs() > MOST_EXACT {
        miss("parseInt() of a number this large");
    }
    number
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
        ("hardwareConcurrency", processors().into()),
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
                let mut fields = Fields::default();
                for pair in iterate(&argument(arguments, 0))? {
                    if let Value::Text(_) = pair {
                        return Err(Stop::type_error(format!("Iterator value {} is not an entry object", pair.show())));
                    }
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
                if target.is_nothing() {
                    return Err(Stop::type_error("Cannot convert undefined or null to object"));
                }
                let Value::Object(object) = &target else {
                    return Err(Stop::gap(format_args!("Object.assign() to a {}", target.type_name())));
                };
                {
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
        (
            "isArray",
            Value::pure("isArray", |arguments| match argument(arguments, 0) {
                Value::Host(host) if host.type_name() == "object" => {
                    only_local(&Value::Host(Rc::clone(&host)), "Array.isArray()")?;
                    if host.kind() == "Proxy" { Err(Stop::gap("Array.isArray() of a Proxy")) } else { Ok(false.into()) }
                }
                other => Ok(matches!(other, Value::List(_)).into()),
            }),
        ),
        (
            "from",
            Value::native("from", |world, arguments| async move {
                let given = argument(&arguments, 0);
                let mut steps = match &given {
                    Value::Object(object) if object.has("length") && !object.has(ITERATOR) => {
                        let length = index(&given.field("length")).filter(|length| *length <= MOST_ITEMS);
                        let length = length.ok_or_else(|| Stop::gap("a list of such a length"))?;
                        if object.fields.borrow().len() > 1 || object.has_accessors() {
                            return Err(Stop::gap("Array.from() of an object with items"));
                        }
                        Steps::Known(Box::new(std::iter::repeat_n(Value::Undefined, length)))
                    }
                    Value::Object(object) if !object.has(ITERATOR) => return Ok(Value::list([])),
                    Value::Bool(_) | Value::Number(_) => return Ok(Value::list([])),
                    _ => Steps::over(&world, given).await?,
                };
                let change = argument(&arguments, 1);
                if matches!(change, Value::Undefined) {
                    return Ok(Value::list(steps.all(&world).await?));
                }
                if !may_be_called(&change) {
                    return Err(Stop::type_error(format!("{} is not a function", change.show())));
                }
                let mut changed = Vec::new();
                while let Some(item) = steps.next(&world).await? {
                    let made = call(&world, &change, arguments.get(2).cloned(), vec![item, changed.len().into()]).await;
                    if made.is_err() {
                        return steps.close_after(&world, made).await;
                    }
                    changed.extend(made);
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
                let change = argument(&arguments, 1);
                if matches!(change, Value::Host(_)) {
                    return Err(Stop::gap("such a second argument of JSON.stringify()"));
                }
                if !change.is_function() {
                    check_for_json(&value, &mut Vec::new())?;
                }
                let value = match change {
                    Value::List(names) => only_fields(&value, &names.borrow()),
                    change if change.is_function() => {
                        let holder = Value::object([("".into(), value)].into_iter().collect());
                        changed(world, change, holder, "".into(), false, 0).await?
                    }
                    _ => value,
                };
                let indent = match argument(&arguments, 2) {
                    Value::Text(text) => text.chars().take(10).collect(),
                    count @ Value::Number(_) => " ".repeat(position(&whole(&count).max(0.0).into(), 10, 0)),
                    _ => String::new(),
                };
                check_for_json(&value, &mut Vec::new())?;
                Ok(stringify(&value, &indent, "").map_or(Value::Undefined, Value::from))
            }),
        ),
        (
            "parse",
            Value::native("parse", |world, arguments| async move {
                let text = to_text(&argument(&arguments, 0));
                let value = Value::read(text.as_bytes()).map_err(|error| {
                    let message = error.to_string();
                    if ["recursion", "surrogate", "escape", "out of range"].iter().any(|why| message.contains(why)) {
                        return Stop::gap(format_args!("this JSON ({message})"));
                    }
                    Stop::named("SyntaxError", format!("invalid JSON: {message}"))
                })?;
                let change = argument(&arguments, 1);
                if !change.is_function() {
                    return Ok(value);
                }
                let holder = Value::object([("".into(), value)].into_iter().collect());
                changed(world, change, holder, "".into(), true, 0).await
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
        counting("hypot", |arguments| hypotenuse(&arguments.iter().map(to_number).collect::<Vec<_>>())),
        extreme("max", f64::NEG_INFINITY, f64::max),
        extreme("min", f64::INFINITY, f64::min),
        counting("pow", |arguments| power(to_number(&argument(arguments, 0)), to_number(&argument(arguments, 1)))),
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
        ("MAX_SAFE_INTEGER", MOST_EXACT.into()),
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
                    let Some(value) = arguments.first() else { return Ok(0.0.into()) };
                    let big = value.as_host::<Big>().map(|big| big.as_number());
                    Ok(match big {
                        Some(number) => number,
                        None => super::bridge::number(&world, value).await?,
                    }
                    .into())
                })),
                number,
            ),
        ),
        (
            "String",
            namespace(
                "String",
                Some(Value::native("String", |world, arguments| async move {
                    let Some(value) = arguments.first() else { return Ok("".into()) };
                    Ok(super::bridge::text(&world, value).await?.into())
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
        asking("isFinite", f64::is_finite),
        asking("isNaN", f64::is_nan),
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
        ("structuredClone", Value::pure("structuredClone", copy)),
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
