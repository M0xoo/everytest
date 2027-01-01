//! `Buffer`, `URL` and `URLSearchParams`.

use std::{
    cell::{Cell, Ref, RefCell},
    rc::Rc,
};

use base64::{
    Engine as _,
    alphabet::{STANDARD, URL_SAFE},
    engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig},
};
use everytest_language::Name;
use url::Url;

use super::{
    World,
    bridge::{self, Remote},
    builtins,
    value::{Fields, Flow, Host, Local, Stop, Value},
};

fn argument(arguments: &[Value], at: usize) -> Value {
    arguments.get(at).cloned().unwrap_or_default()
}

/// A `Buffer`.
pub struct Bytes {
    content: RefCell<Vec<u8>>,
    /// How many there are, also while they are only in Node.
    length: Cell<usize>,
    /// Whether `content` is not what it holds: Node has it, and nothing here looked at it yet.
    is_unread: Cell<bool>,
    /// The same one in Node, once it is known there: what Node writes into it is seen here too.
    pub origin: RefCell<Option<Rc<Remote>>>,
}

/// An `ArrayBuffer`: what a `Buffer` keeps its bytes in.
pub struct Memory(pub Vec<u8>);

impl Host for Memory {
    fn kind(&self) -> &'static str {
        "ArrayBuffer"
    }

    fn get(&self, name: &str) -> Option<Value> {
        (name == "byteLength").then(|| self.0.len().into())
    }

    fn call(self: Rc<Self>, _: Rc<World>, method: Name, _: Vec<Value>) -> Local<Flow<Value>> {
        Box::pin(std::future::ready(Err(Stop::gap(format_args!("{method}() of an ArrayBuffer")))))
    }

    fn describe(&self) -> String {
        "[object ArrayBuffer]".into()
    }

    fn is_equal(&self, other: &Value) -> bool {
        other.as_host::<Self>().is_some_and(|other| other.0 == self.0)
    }
}

const LENIENT: GeneralPurposeConfig = GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent);
const BASE64: GeneralPurpose = GeneralPurpose::new(&STANDARD, LENIENT);
const BASE64_URL: GeneralPurpose = GeneralPurpose::new(&URL_SAFE, LENIENT.with_encode_padding(false));

pub fn to_base64(bytes: &[u8]) -> String {
    BASE64.encode(bytes)
}

pub fn from_base64(text: &str) -> Vec<u8> {
    if let Ok(bytes) = BASE64.decode(text) {
        return bytes;
    }
    // Both alphabets are fine, as they are for Node.
    let text: String = text
        .chars()
        .filter(|character| !character.is_whitespace())
        .map(|character| match character {
            '-' => '+',
            '_' => '/',
            other => other,
        })
        .collect();
    BASE64.decode(text).unwrap_or_default()
}

impl Bytes {
    pub fn value(bytes: Vec<u8>) -> Value {
        Value::Host(Rc::new(Self::new(bytes)))
    }

    pub fn new(bytes: Vec<u8>) -> Self {
        let length = Cell::new(bytes.len());
        Self { content: RefCell::new(bytes), length, is_unread: Cell::default(), origin: RefCell::default() }
    }

    /// One whose content is still in Node.
    pub fn unread(length: usize) -> Self {
        let bytes = Self::new(Vec::new());
        bytes.length.set(length);
        bytes.is_unread.set(true);
        bytes
    }

    pub fn is_unread(&self) -> bool {
        self.is_unread.get()
    }

    /// Node wrote into it, so what is here says nothing any more.
    pub fn forget(&self) {
        self.content.take();
        self.is_unread.set(true);
    }

    pub fn content(&self) -> Ref<'_, Vec<u8>> {
        if self.is_unread() {
            // Whoever looks here had to ask for it before, so the file goes to Node.
            let _ = Stop::gap("looking here into a large buffer of Node");
        }
        self.content.borrow()
    }

    pub fn replace(&self, content: Vec<u8>) {
        self.length.set(content.len());
        self.is_unread.set(false);
        *self.content.borrow_mut() = content;
    }

    fn from(value: &Value, encoding: &Value) -> Flow<Vec<u8>> {
        if let Some(bytes) = value.as_host::<Self>() {
            return Ok(bytes.content().clone());
        }
        if let Some(memory) = value.as_host::<Memory>() {
            return Ok(memory.0.clone());
        }
        match value {
            Value::Text(text) => decode(text, encoding.as_text().map_or("utf8", |encoding| encoding)),
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "a byte keeps the lowest bits, as in Node"
            )]
            Value::List(items) => Ok(items.borrow().iter().map(|item| item.to_number() as i64 as u8).collect()),
            _ => Err(Stop::gap("Buffer.from() of this")),
        }
    }

    /// What a buffer is filled with, again and again.
    fn filler(value: &Value, encoding: &Value) -> Flow<Vec<u8>> {
        let bytes = match value {
            Value::Undefined => Vec::new(),
            Value::Number(byte) => Self::from(&Value::list([(*byte).into()]), &Value::Undefined)?,
            other => Self::from(other, encoding)?,
        };
        Ok(if bytes.is_empty() { vec![0] } else { bytes })
    }

    fn fill(&self, given: &[Value]) -> Flow<()> {
        // The encoding comes last, wherever that is.
        let (encoding, range) = match given.get(1..).unwrap_or_default() {
            [range @ .., encoding @ Value::Text(_)] => (encoding.clone(), range),
            range => (Value::Undefined, range),
        };
        let filler = Self::filler(&argument(given, 0), &encoding)?;
        let mut content = self.content.borrow_mut();
        let length = content.len();
        let edge = |at: usize, usual: usize| match range.get(at) {
            None | Some(Value::Undefined) => Ok(usual),
            Some(edge) => builtins::index(edge).filter(|edge| *edge <= length).ok_or_else(|| {
                let name = ["offset", "end"][at];
                let message = format!(
                    "The value of \"{name}\" is out of range. It must be >= 0 && <= {length}. Received {}",
                    edge.to_text()
                );
                Stop::named("RangeError", message)
            }),
        };
        let (from, to) = (edge(0, 0)?, edge(1, length)?);
        let part = content.get_mut(from..to).unwrap_or_default();
        part.iter_mut().zip(filler.iter().cycle()).for_each(|(byte, filler)| *byte = *filler);
        Ok(())
    }
}

impl Bytes {
    /// Reads a number of a kind such as `UInt32BE`, or of `length` bytes if the kind does not say.
    fn number(&self, kind: &str, at: &Value, length: &Value) -> Flow<Value> {
        let missing = || Stop::gap(format_args!("read{kind}() of a buffer"));
        let is_big = !kind.ends_with("LE");
        let (is_signed, bits) = match kind.trim_end_matches("BE").trim_end_matches("LE") {
            "UInt8" | "Uint8" => (false, 8),
            "UInt16" | "Uint16" => (false, 16),
            "UInt32" | "Uint32" => (false, 32),
            "Int8" => (true, 8),
            "Int16" => (true, 16),
            "Int32" => (true, 32),
            "UInt" | "Uint" | "Int" => match builtins::index(length) {
                Some(length @ 1..=6) => (!kind.starts_with('U'), length * 8),
                _ => return Err(Stop::named("RangeError", "a number has 1 to 6 bytes".to_owned())),
            },
            _ => return Err(missing()),
        };
        let at = builtins::index(at).unwrap_or(0);
        let content = self.content();
        let Some(bytes) = content.get(at..at + bits / 8) else {
            return Err(Stop::named("RangeError", format!("there are not {} bytes at {at}", bits / 8)));
        };
        let push = |number: i64, byte: &u8| number << 8 | i64::from(*byte);
        let number = if is_big { bytes.iter().fold(0, push) } else { bytes.iter().rev().fold(0, push) };
        let is_negative = is_signed && number >> (bits - 1) == 1;
        #[expect(clippy::cast_precision_loss, reason = "at most 48 bits")]
        Ok((if is_negative { number - (1 << bits) } else { number } as f64).into())
    }
}

impl Bytes {
    pub fn numbers(&self) -> Vec<Value> {
        self.content().iter().map(|byte| f64::from(*byte).into()).collect()
    }
}

fn decode(text: &str, encoding: &str) -> Flow<Vec<u8>> {
    Ok(match encoding {
        "utf8" | "utf-8" => text.as_bytes().to_vec(),
        "base64" | "base64url" => from_base64(text),
        "hex" => (0..text.len() / 2).map_while(|at| u8::from_str_radix(text.get(at * 2..at * 2 + 2)?, 16).ok()).collect(),
        other => return Err(Stop::gap(format_args!("the encoding \"{other}\""))),
    })
}

fn encode(bytes: &[u8], encoding: &str) -> Flow<String> {
    use std::fmt::Write as _;
    Ok(match encoding {
        "utf8" | "utf-8" => String::from_utf8_lossy(bytes).into_owned(),
        "base64" => to_base64(bytes),
        "base64url" => BASE64_URL.encode(bytes),
        "hex" => bytes.iter().fold(String::new(), |mut text, byte| {
            let _ = write!(text, "{byte:02x}");
            text
        }),
        other => return Err(Stop::gap(format_args!("the encoding \"{other}\""))),
    })
}

impl Host for Bytes {
    fn kind(&self) -> &'static str {
        "Buffer"
    }

    fn get(&self, name: &str) -> Option<Value> {
        if matches!(name, "length" | "byteLength") {
            return Some(self.length.get().into());
        }
        if name == "buffer" {
            return Some(Value::Host(Rc::new(Memory(self.content().clone()))));
        }
        let at: usize = name.parse().ok()?;
        Some(self.content().get(at).map_or(Value::Undefined, |byte| f64::from(*byte).into()))
    }

    fn call(self: Rc<Self>, world: Rc<World>, method: Name, arguments: Vec<Value>) -> Local<Flow<Value>> {
        /// Methods of a list that leave it as it is.
        const READING: &[&str] = &[
            "at",
            "entries",
            "every",
            "filter",
            "find",
            "findIndex",
            "findLast",
            "findLastIndex",
            "forEach",
            "indexOf",
            "join",
            "keys",
            "lastIndexOf",
            "map",
            "reduce",
            "reduceRight",
            "some",
            "values",
        ];
        if READING.contains(&&*method) {
            return Box::pin(async move {
                let numbers = Value::list(self.numbers());
                let found = builtins::call_method(&world, &numbers, &method, arguments).await?;
                let is_buffer = matches!(&*method, "filter" | "map");
                if is_buffer { Self::from(&found, &Value::Undefined).map(Self::value) } else { Ok(found) }
            });
        }
        let first = argument(&arguments, 0);
        let outcome = match &*method {
            "toString" => encode(&self.content(), first.as_text().map_or("utf8", |encoding| encoding)).map(Value::from),
            "equals" => Ok(first.as_host::<Self>().is_some_and(|other| *other.content() == *self.content()).into()),
            "includes" if arguments.len() > 1 => Err(Stop::gap("includes() of a buffer with a second argument")),
            "includes" => Self::from(&first, &Value::Undefined)
                .map(|part| (part.is_empty() || self.content().windows(part.len()).any(|here| here == part)).into()),
            "slice" | "subarray" => {
                // Its parts share their bytes with it, so Node makes those of one that it may write into.
                let origin = self.origin.borrow().clone();
                if let Some(origin) = origin {
                    return Box::pin(async move { origin.invoke(&world, &method, Some(&method), &arguments, false).await });
                }
                let length = self.content().len();
                let from = builtins::position(&first, length, 0);
                let to = builtins::position(&argument(&arguments, 1), length, length);
                Ok(Self::value(self.content().get(from..to).unwrap_or_default().to_vec()))
            }
            "fill" => {
                let origin = self.origin.borrow().clone();
                if let Some(origin) = origin {
                    return Box::pin(async move { origin.invoke(&world, &method, Some(&method), &arguments, false).await });
                }
                self.fill(&arguments).map(|()| Value::Host(self))
            }
            name if let Some(number) = name.strip_prefix("read") => self.number(number, &first, &argument(&arguments, 1)),
            _ => Err(Stop::gap(format_args!("{method}() of a buffer"))),
        };
        Box::pin(std::future::ready(outcome))
    }

    /// Its methods answer at once, also where Node is asked.
    fn takes_time(&self, _: &str) -> bool {
        false
    }

    fn describe(&self) -> String {
        String::from_utf8_lossy(&self.content()).into_owned()
    }

    fn is_equal(&self, other: &Value) -> bool {
        other.as_host::<Self>().is_some_and(|other| *other.content() == *self.content())
    }
}

/// A member of `Buffer` that Node has to answer for things that live there, such as a `Uint8Array`.
fn shared(name: &'static str, local: fn(&[Value]) -> Flow<Value>) -> (&'static str, Value) {
    let body = move |world: Rc<World>, given: Vec<Value>| async move {
        // Of an `ArrayBuffer` it can be a part, which shares its bytes.
        let is_part = given.len() > 1 && argument(&given, 0).as_host::<Memory>().is_some();
        if !is_part && !given.iter().any(bridge::holds_remote) {
            return local(&given);
        }
        let buffer = world.bridge.global(&world, "Buffer").await?;
        let Some(buffer) = buffer.as_host::<Remote>() else { return Err(Stop::missing(name)) };
        buffer.invoke(&world, name, Some(name), &given, false).await
    };
    (name, Value::native(name, body))
}

/// The members of `Buffer`.
pub fn buffer() -> Vec<(&'static str, Value)> {
    vec![
        shared("from", |given| Ok(Bytes::value(Bytes::from(&argument(given, 0), &argument(given, 1))?))),
        ("isBuffer", Value::pure("isBuffer", |given| Ok(argument(given, 0).as_host::<Bytes>().is_some().into()))),
        (
            "alloc",
            Value::pure("alloc", |given| {
                let filler = Bytes::filler(&argument(given, 1), &argument(given, 2))?;
                let length = builtins::index(&argument(given, 0)).unwrap_or(0);
                Ok(Bytes::value(filler.into_iter().cycle().take(length).collect()))
            }),
        ),
        shared("byteLength", |given| Ok(Bytes::from(&argument(given, 0), &argument(given, 1))?.len().into())),
        (
            "compare",
            Value::pure("compare", |given| {
                let (one, other) = (argument(given, 0), argument(given, 1));
                let (Some(one), Some(other)) = (one.as_host::<Bytes>(), other.as_host::<Bytes>()) else {
                    return Err(Stop::gap("Buffer.compare() of something else"));
                };
                Ok(Value::Number(f64::from(one.content().cmp(&other.content()) as i8)))
            }),
        ),
        shared("concat", |given| {
            let mut all = Vec::new();
            for part in builtins::iterate(&argument(given, 0))? {
                all.extend(Bytes::from(&part, &Value::Undefined)?);
            }
            Ok(Bytes::value(all))
        }),
    ]
}

/// A `URL`.
pub struct Address(Rc<RefCell<Url>>);

/// A `URLSearchParams`, on its own or as a part of an address.
pub struct Query {
    pairs: RefCell<Vec<(String, String)>>,
    address: Option<Rc<RefCell<Url>>>,
}

impl Address {
    pub fn value(url: Url) -> Value {
        Value::Host(Rc::new(Self(Rc::new(RefCell::new(url)))))
    }

    pub fn parse(address: &Value, base: &Value) -> Flow<Url> {
        let text = address.to_text();
        let invalid = || Stop::type_error("Invalid URL");
        match base {
            Value::Undefined => Url::parse(&text),
            base => Url::parse(&base.to_text()).map_err(|_| invalid())?.join(&text),
        }
        .map_err(|_| invalid())
    }

    /// Changes one of its parts.
    pub fn set(&self, name: &str, value: &Value) -> Flow<()> {
        let text = value.to_text();
        let mut url = self.0.borrow_mut();
        // What makes no sense is ignored, as a browser does.
        match name {
            "href" => *url = Self::parse(value, &Value::Undefined)?,
            "pathname" => url.set_path(&text),
            "search" => url.set_query(Some(text.trim_start_matches('?')).filter(|query| !query.is_empty())),
            "hash" => url.set_fragment(Some(text.trim_start_matches('#')).filter(|hash| !hash.is_empty())),
            "hostname" => drop(url.set_host(Some(&text))),
            "port" => drop(url.set_port(text.parse().ok())),
            "protocol" => drop(url.set_scheme(text.trim_end_matches(':'))),
            "username" => drop(url.set_username(&text)),
            "password" => drop(url.set_password(Some(&text))),
            _ => return Err(Stop::gap(format_args!("setting \"{name}\" of a URL"))),
        }
        Ok(())
    }
}

impl Host for Address {
    fn kind(&self) -> &'static str {
        "URL"
    }

    fn get(&self, name: &str) -> Option<Value> {
        let url = self.0.borrow();
        let port = || url.port().map(|port| port.to_string()).unwrap_or_default();
        let prefixed = |prefix: char, part: Option<&str>| {
            part.filter(|part| !part.is_empty()).map(|part| format!("{prefix}{part}")).unwrap_or_default()
        };
        Some(match name {
            "href" => url.as_str().into(),
            "origin" => url.origin().ascii_serialization().into(),
            "protocol" => format!("{}:", url.scheme()).into(),
            "hostname" => url.host_str().unwrap_or_default().into(),
            "host" => format!("{}{}", url.host_str().unwrap_or_default(), prefixed(':', Some(&port()))).into(),
            "port" => port().into(),
            "pathname" => url.path().into(),
            "search" => prefixed('?', url.query()).into(),
            "hash" => prefixed('#', url.fragment()).into(),
            "username" => url.username().into(),
            "password" => url.password().unwrap_or_default().into(),
            "searchParams" => Value::Host(Rc::new(Query {
                pairs: RefCell::new(url.query_pairs().into_owned().collect()),
                address: Some(Rc::clone(&self.0)),
            })),
            _ => return None,
        })
    }

    fn call(self: Rc<Self>, _: Rc<World>, method: Name, _: Vec<Value>) -> Local<Flow<Value>> {
        let outcome = match &*method {
            "toString" | "toJSON" => Ok(self.describe().into()),
            _ => Err(Stop::gap(format_args!("{method}() of a URL"))),
        };
        Box::pin(std::future::ready(outcome))
    }

    fn describe(&self) -> String {
        self.0.borrow().to_string()
    }

    fn is_equal(&self, other: &Value) -> bool {
        other.as_host::<Self>().is_some_and(|other| *other.0.borrow() == *self.0.borrow())
    }
}

impl Query {
    pub fn read(given: &Value) -> Flow<Vec<(String, String)>> {
        if let Some(query) = given.as_host::<Self>() {
            return Ok(query.now());
        }
        Ok(match given {
            Value::Undefined => Vec::new(),
            Value::Object(object) => {
                object.fields.borrow().iter().map(|(name, value)| (name.to_string(), value.to_text())).collect()
            }
            Value::Text(text) => url::form_urlencoded::parse(text.trim_start_matches('?').as_bytes()).into_owned().collect(),
            other => {
                let mut pairs = Vec::new();
                for pair in builtins::iterate(other)? {
                    let mut pair = builtins::iterate(&pair)?.into_iter().map(|part| part.to_text());
                    pairs.push((pair.next().unwrap_or_default(), pair.next().unwrap_or_default()));
                }
                pairs
            }
        })
    }

    pub fn value(pairs: Vec<(String, String)>) -> Value {
        Value::Host(Rc::new(Self { pairs: RefCell::new(pairs), address: None }))
    }

    /// Its pairs; those of an address may have been changed there.
    pub fn now(&self) -> Vec<(String, String)> {
        match &self.address {
            Some(url) => url.borrow().query_pairs().into_owned().collect(),
            None => self.pairs.borrow().clone(),
        }
    }

    fn change(&self, change: impl FnOnce(&mut Vec<(String, String)>)) -> Value {
        let mut pairs = self.now();
        change(&mut pairs);
        if let Some(url) = &self.address {
            let text = serialize(&pairs);
            url.borrow_mut().set_query(Some(&*text).filter(|text| !text.is_empty()));
        }
        *self.pairs.borrow_mut() = pairs;
        Value::Undefined
    }

    /// `[name, value]` for each, as a loop sees them.
    pub fn items(&self) -> Vec<Value> {
        self.now().into_iter().map(|(name, value)| Value::list([name.into(), value.into()])).collect()
    }
}

pub fn serialize(pairs: &[(String, String)]) -> String {
    url::form_urlencoded::Serializer::new(String::new()).extend_pairs(pairs).finish()
}

impl Host for Query {
    fn kind(&self) -> &'static str {
        "URLSearchParams"
    }

    fn get(&self, name: &str) -> Option<Value> {
        (name == "size").then(|| self.now().len().into())
    }

    fn call(self: Rc<Self>, world: Rc<World>, method: Name, arguments: Vec<Value>) -> Local<Flow<Value>> {
        Box::pin(async move {
            let name = argument(&arguments, 0).to_text();
            let given = argument(&arguments, 1).to_text();
            let found = || self.now().into_iter().filter(|(known, _)| *known == name).map(|(_, value)| Value::from(value));
            Ok(match &*method {
                "get" => found().next().unwrap_or(Value::Null),
                "getAll" => Value::list(found()),
                "has" => found().next().is_some().into(),
                "append" => self.change(|pairs| pairs.push((name, given))),
                "delete" => self.change(|pairs| pairs.retain(|(known, _)| *known != name)),
                "set" => self.change(|pairs| {
                    let at = pairs.iter().position(|(known, _)| *known == name).unwrap_or(pairs.len());
                    let mut position = 0;
                    pairs.retain(|(known, _)| {
                        position += 1;
                        *known != name || position == at + 1
                    });
                    match pairs.get_mut(at) {
                        Some(pair) => pair.1 = given,
                        None => pairs.push((name, given)),
                    }
                }),
                "sort" => self.change(|pairs| pairs.sort_by(|a, b| a.0.cmp(&b.0))),
                "toString" => self.describe().into(),
                "entries" => super::builtins::Cursor::over(self.items()),
                "keys" => super::builtins::Cursor::over(self.now().into_iter().map(|(name, _)| name.into())),
                "values" => super::builtins::Cursor::over(self.now().into_iter().map(|(_, value)| value.into())),
                "forEach" => {
                    for (name, value) in self.now() {
                        super::interpret::call(&world, &argument(&arguments, 0), None, vec![value.into(), name.into()]).await?;
                    }
                    Value::Undefined
                }
                _ => return Err(Stop::gap(format_args!("{method}() of URLSearchParams"))),
            })
        })
    }

    fn describe(&self) -> String {
        serialize(&self.now())
    }
}

/// `{ name: value }` of a list of pairs, for things that show headers.
pub fn fields(pairs: impl IntoIterator<Item = (String, String)>) -> Value {
    Value::object(pairs.into_iter().map(|(name, value)| (name.into(), value.into())).collect::<Fields>())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_it_writes() {
        for encoding in ["utf8", "base64", "base64url", "hex"] {
            assert_eq!(decode(&encode(b"h\xc3\xa4?>~", encoding).ok().unwrap(), encoding).ok().unwrap(), b"h\xc3\xa4?>~");
        }
        assert_eq!(from_base64("YWJj"), b"abc");
        assert_eq!(from_base64("YQ"), b"a");
    }

    #[test]
    fn changes_the_query_of_an_address() {
        let address = Address(Rc::new(RefCell::new(Url::parse("http://a.test/x?b=1&c=2&b=3").unwrap())));
        let query = address.get("searchParams").unwrap().as_host::<Query>().unwrap();
        query.change(|pairs| pairs.retain(|(name, _)| name != "b"));
        assert_eq!(address.describe(), "http://a.test/x?c=2");
        assert_eq!(address.get("search").unwrap().to_text(), "?c=2");
    }
}
