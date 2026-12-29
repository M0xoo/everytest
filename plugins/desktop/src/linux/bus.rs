//! The bus that apps tell assistive technology about themselves on. What is asked at once is sent at once, as one element takes
//! several questions and a window has hundreds of elements.

use std::{
    collections::HashMap,
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU32, Ordering},
    },
};

use everytest_app_sdk::Area;
use everytest_plugin_sdk::{PluginError, Result};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{
        UnixStream,
        unix::{OwnedReadHalf, OwnedWriteHalf},
    },
    sync::{Mutex as Turn, oneshot, watch},
};

const BUS: &str = "org.freedesktop.DBus";
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";
/// The sizes that the protocol allows a message and what comes before its body.
const LARGEST: usize = 128 << 20;
const HEAD: usize = 16;

const METHOD: u8 = 1;
const ANSWER: u8 = 2;
const ERROR: u8 = 3;
const SIGNAL: u8 = 4;

const PATH: u8 = 1;
const INTERFACE: u8 = 2;
const MEMBER: u8 = 3;
const ANSWERS: u8 = 5;
const TO: u8 = 6;
const SIGNATURE: u8 = 8;

/// An object that an app has on the bus.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Object {
    pub app: Arc<str>,
    pub path: Arc<str>,
}

impl Object {
    pub fn new(app: &str, path: &str) -> Self {
        Self { app: app.into(), path: path.into() }
    }
}

pub enum Value<'a> {
    Text(&'a str),
    Texts(&'a [&'a str]),
    Int(i32),
    Count(u32),
    /// Where any value may be.
    AnyNumber(f64),
}

/// One question or order.
pub struct Call<'a> {
    pub to: &'a Object,
    pub interface: &'a str,
    pub member: &'a str,
    pub values: &'a [Value<'a>],
}

impl<'a> Call<'a> {
    pub fn property(to: &'a Object, about: &'a [Value<'a>; 2]) -> Self {
        Self { to, interface: PROPERTIES, member: "Get", values: about }
    }
}

type Waiting = Arc<Mutex<Option<HashMap<u32, oneshot::Sender<Option<Answer>>>>>>;

pub struct Bus {
    writer: Turn<OwnedWriteHalf>,
    waiting: Waiting,
    serial: AtomicU32,
}

impl Bus {
    /// Counts up `changes` with every signal it gets.
    pub async fn connect(address: &str, changes: Arc<watch::Sender<u64>>) -> Result<Self> {
        let path = address.split(',').find_map(|part| part.strip_prefix("unix:path="));
        let path = path.ok_or_else(|| PluginError::internal(format!("no socket in the address {address}")))?;
        let (reader, writer) = greet(Path::new(path)).await.map_err(PluginError::internal)?;
        let waiting: Waiting = Arc::new(Mutex::new(Some(HashMap::new())));
        tokio::spawn(listen(reader, Arc::clone(&waiting), changes));
        let bus = Self { writer: Turn::new(writer), waiting, serial: AtomicU32::new(0) };
        bus.of_bus("Hello", &[]).await?;
        Ok(bus)
    }

    /// Asks the bus itself.
    async fn of_bus(&self, member: &str, values: &[Value<'_>]) -> Result<Answer> {
        let to = Object::new(BUS, "/org/freedesktop/DBus");
        self.ask(Call { to: &to, interface: BUS, member, values }).await
    }

    pub async fn hear(&self, interface: &str) -> Result<()> {
        self.of_bus("AddMatch", &[Value::Text(&format!("type='signal',interface='{interface}'"))]).await.map(drop)
    }

    pub async fn ask(&self, call: Call<'_>) -> Result<Answer> {
        let what = format!("{}.{}", call.interface, call.member);
        let answer = self.ask_all(&[call]).await?.pop().flatten();
        answer.ok_or_else(|| PluginError::internal(format!("nobody answers {what}")))
    }

    /// The answers in the order of the calls, none where an app cannot do what it was asked.
    pub async fn ask_all(&self, calls: &[Call<'_>]) -> Result<Vec<Option<Answer>>> {
        let gone = || PluginError::closed("the accessibility bus is gone");
        let mut bytes = Vec::with_capacity(calls.len() * 256);
        let mut answers = Vec::with_capacity(calls.len());
        {
            let mut waiting = self.waiting.lock().unwrap();
            let waiting = waiting.as_mut().ok_or_else(gone)?;
            for call in calls {
                let serial = self.serial.fetch_add(1, Ordering::Relaxed) + 1;
                let (sender, answer) = oneshot::channel();
                waiting.insert(serial, sender);
                write_call(&mut bytes, serial, call);
                answers.push(answer);
            }
        }
        self.writer.lock().await.write_all(&bytes).await.map_err(|_| gone())?;
        let mut all = Vec::with_capacity(answers.len());
        for answer in answers {
            all.push(answer.await.map_err(|_| gone())?);
        }
        Ok(all)
    }
}

async fn greet(path: &Path) -> std::io::Result<(BufReader<OwnedReadHalf>, OwnedWriteHalf)> {
    let (reader, mut writer) = UnixStream::connect(path).await?.into_split();
    let mut reader = BufReader::with_capacity(1 << 16, reader);
    // SAFETY: only reads who runs this.
    let user = unsafe { libc::getuid() }.to_string();
    let name: String = user.bytes().map(|digit| format!("{digit:02x}")).collect();
    writer.write_all(format!("\0AUTH EXTERNAL {name}\r\n").as_bytes()).await?;
    let mut said = String::new();
    reader.read_line(&mut said).await?;
    if !said.starts_with("OK ") {
        return Err(std::io::Error::other(format!("the bus does not let us in: {}", said.trim())));
    }
    writer.write_all(b"BEGIN\r\n").await?;
    Ok((reader, writer))
}

async fn listen(mut reader: BufReader<OwnedReadHalf>, waiting: Waiting, changes: Arc<watch::Sender<u64>>) {
    while let Ok(message) = read_message(&mut reader).await {
        match message.kind {
            SIGNAL => changes.send_modify(|changes| *changes += 1),
            ANSWER | ERROR => {
                let sender = waiting.lock().unwrap().as_mut().and_then(|waiting| waiting.remove(&message.answers));
                if let Some(sender) = sender {
                    let _ = sender.send((message.kind == ANSWER).then_some(message.answer));
                }
            }
            _ => {}
        }
    }
    // Whoever still waits learns that there will be no answer.
    waiting.lock().unwrap().take();
    changes.send_modify(|changes| *changes += 1);
}

struct Message {
    kind: u8,
    answers: u32,
    answer: Answer,
}

async fn read_message(reader: &mut BufReader<OwnedReadHalf>) -> std::io::Result<Message> {
    let broken = || std::io::Error::other("this is not D-Bus");
    let mut head = [0; HEAD];
    reader.read_exact(&mut head).await?;
    // Everybody writes in the order of the processor, and they all run on this one.
    let number = |at: usize| u32::from_ne_bytes([head[at], head[at + 1], head[at + 2], head[at + 3]]) as usize;
    let (body, fields) = (number(4), number(12));
    let start = (HEAD + fields).next_multiple_of(8);
    if start + body > LARGEST {
        return Err(broken());
    }
    let mut bytes = vec![0; start + body];
    bytes[..HEAD].copy_from_slice(&head);
    reader.read_exact(&mut bytes[HEAD..]).await?;
    let mut answer = Answer { bytes, at: HEAD };
    let mut answers = 0;
    while answer.at < HEAD + fields {
        answer.align(8);
        let field = answer.byte().ok_or_else(broken)?;
        match (field, &*answer.signature().ok_or_else(broken)?) {
            (ANSWERS, _) => answers = answer.count().ok_or_else(broken)?,
            (_, "g") => drop(answer.signature()),
            (_, "u") => drop(answer.count()),
            _ => drop(answer.text().ok_or_else(broken)?),
        }
    }
    answer.at = start;
    Ok(Message { kind: head[1], answers, answer })
}

// --- writing ---

fn pad(bytes: &mut Vec<u8>, start: usize, size: usize) {
    bytes.resize(start + (bytes.len() - start).next_multiple_of(size), 0);
}

fn put_count(bytes: &mut Vec<u8>, start: usize, count: usize) {
    pad(bytes, start, 4);
    bytes.extend(u32::try_from(count).unwrap_or(u32::MAX).to_ne_bytes());
}

fn put_text(bytes: &mut Vec<u8>, start: usize, text: &str) {
    put_count(bytes, start, text.len());
    bytes.extend(text.as_bytes());
    bytes.push(0);
}

fn put_signature(bytes: &mut Vec<u8>, signature: &str) {
    bytes.push(u8::try_from(signature.len()).unwrap_or_default());
    bytes.extend(signature.as_bytes());
    bytes.push(0);
}

/// Sets a count that was left open.
fn set_count(bytes: &mut [u8], at: usize, count: usize) {
    bytes[at..at + 4].copy_from_slice(&u32::try_from(count).unwrap_or(u32::MAX).to_ne_bytes());
}

fn write_call(bytes: &mut Vec<u8>, serial: u32, call: &Call<'_>) {
    const ORDER: u8 = if cfg!(target_endian = "little") { b'l' } else { b'B' };
    const VERSION: u8 = 1;
    let start = bytes.len();
    bytes.extend([ORDER, METHOD, 0, VERSION]);
    put_count(bytes, start, 0);
    bytes.extend(serial.to_ne_bytes());
    put_count(bytes, start, 0);
    let signature: String = call
        .values
        .iter()
        .map(|value| match value {
            Value::Text(_) => "s",
            Value::Texts(_) => "as",
            Value::Int(_) => "i",
            Value::Count(_) => "u",
            Value::AnyNumber(_) => "v",
        })
        .collect();
    for (field, kind, text) in [
        (PATH, "o", &*call.to.path),
        (INTERFACE, "s", call.interface),
        (MEMBER, "s", call.member),
        (TO, "s", &*call.to.app),
        (SIGNATURE, "g", &*signature),
    ] {
        if field == SIGNATURE && text.is_empty() {
            continue;
        }
        pad(bytes, start, 8);
        bytes.push(field);
        put_signature(bytes, kind);
        if kind == "g" { put_signature(bytes, text) } else { put_text(bytes, start, text) }
    }
    let fields = bytes.len() - start - HEAD;
    set_count(bytes, start + 12, fields);
    pad(bytes, start, 8);
    let body = bytes.len();
    for value in call.values {
        match value {
            Value::Text(text) => put_text(bytes, start, text),
            Value::Texts(texts) => {
                put_count(bytes, start, 0);
                let from = bytes.len();
                texts.iter().for_each(|text| put_text(bytes, start, text));
                let size = bytes.len() - from;
                set_count(bytes, from - 4, size);
            }
            Value::Int(number) => {
                pad(bytes, start, 4);
                bytes.extend(number.to_ne_bytes());
            }
            Value::Count(number) => {
                pad(bytes, start, 4);
                bytes.extend(number.to_ne_bytes());
            }
            Value::AnyNumber(number) => {
                put_signature(bytes, "d");
                pad(bytes, start, 8);
                bytes.extend(number.to_ne_bytes());
            }
        }
    }
    let size = bytes.len() - body;
    set_count(bytes, start + 4, size);
}

// --- reading ---

/// The values of an answer, one after the other. None where it says something else than expected.
pub struct Answer {
    bytes: Vec<u8>,
    at: usize,
}

impl Answer {
    fn align(&mut self, size: usize) {
        self.at = self.at.next_multiple_of(size);
    }

    fn take<const SIZE: usize>(&mut self) -> Option<[u8; SIZE]> {
        self.align(SIZE);
        let taken = self.bytes.get(self.at..self.at + SIZE)?.try_into().ok()?;
        self.at += SIZE;
        Some(taken)
    }

    fn byte(&mut self) -> Option<u8> {
        self.take::<1>().map(|[byte]| byte)
    }

    pub fn count(&mut self) -> Option<u32> {
        self.take().map(u32::from_ne_bytes)
    }

    fn int(&mut self) -> Option<i32> {
        self.take().map(i32::from_ne_bytes)
    }

    pub fn is(&mut self) -> Option<bool> {
        self.count().map(|is| is != 0)
    }

    fn number(&mut self) -> Option<f64> {
        self.take().map(f64::from_ne_bytes)
    }

    fn words(&mut self, size: usize) -> Option<String> {
        let words = String::from_utf8_lossy(self.bytes.get(self.at..self.at + size)?).into_owned();
        self.at += size + 1;
        Some(words)
    }

    pub fn text(&mut self) -> Option<String> {
        let size = self.count()? as usize;
        self.words(size)
    }

    fn signature(&mut self) -> Option<String> {
        let size = self.byte()?.into();
        self.words(size)
    }

    /// Goes into a value that could be of any kind.
    fn open(&mut self, kind: &str) -> Option<()> {
        (self.signature()? == kind).then_some(())
    }

    pub fn any_text(&mut self) -> Option<String> {
        self.open("s")?;
        self.text()
    }

    pub fn any_number(&mut self) -> Option<f64> {
        self.open("d")?;
        self.number()
    }

    pub fn area(&mut self) -> Option<Area> {
        self.align(8);
        let [left, top, width, height] = [self.int()?, self.int()?, self.int()?, self.int()?].map(f64::from);
        Some(Area { left, top, right: left + width, bottom: top + height })
    }

    pub fn object(&mut self) -> Option<Object> {
        self.align(8);
        Some(Object { app: self.text()?.into(), path: self.text()?.into() })
    }

    /// A list of what `read` reads, which starts at multiples of `size`.
    pub fn list<T>(&mut self, size: usize, mut read: impl FnMut(&mut Self) -> Option<T>) -> Option<Vec<T>> {
        let bytes = self.count()? as usize;
        self.align(size);
        let end = self.at + bytes;
        let mut list = Vec::new();
        while self.at < end {
            self.align(size);
            list.push(read(self)?);
        }
        Some(list)
    }

    pub fn objects(&mut self) -> Option<Vec<Object>> {
        self.list(8, Self::object)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body_of(bytes: &[u8]) -> Answer {
        let fields = u32::from_ne_bytes(bytes[12..16].try_into().unwrap()) as usize;
        Answer { bytes: bytes.to_vec(), at: (HEAD + fields).next_multiple_of(8) }
    }

    #[test]
    fn reads_what_it_writes() {
        let to = Object::new(":1.2", "/org/a11y/atspi/accessible/3");
        let values = [Value::Text("né"), Value::Texts(&["a", "bcd"]), Value::Int(-7), Value::AnyNumber(2.5), Value::Count(9)];
        // The second one starts where the first one ends, and has places of its own.
        let mut bytes = Vec::new();
        write_call(&mut bytes, 1, &Call { to: &to, interface: "a.b", member: "First", values: &[Value::Text("x")] });
        let first = bytes.len();
        write_call(&mut bytes, 2, &Call { to: &to, interface: "a.b", member: "Second", values: &values });
        let mut body = body_of(&bytes[first..]);
        assert_eq!(body.text().as_deref(), Some("né"));
        assert_eq!(body.list(4, Answer::text).unwrap(), ["a", "bcd"]);
        assert_eq!(body.int(), Some(-7));
        assert_eq!(body.any_number(), Some(2.5));
        assert_eq!(body.count(), Some(9));
        assert_eq!(body.count(), None);
        assert_eq!(body_of(&bytes[..first]).text().as_deref(), Some("x"));
    }

    #[test]
    fn knows_when_a_value_is_of_another_kind() {
        let to = Object::new("a", "/");
        let mut bytes = Vec::new();
        write_call(&mut bytes, 1, &Call { to: &to, interface: "a", member: "b", values: &[Value::AnyNumber(1.0)] });
        assert_eq!(body_of(&bytes).any_text(), None);
    }
}
