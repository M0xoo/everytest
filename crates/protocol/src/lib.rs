//! The contract between the engine and its plugins.
//!
//! A plugin is a separate process. The engine writes [`Request`]s to its stdin and reads
//! [`Message`]s from its stdout, one JSON object per line. Payloads stay raw JSON, so the engine
//! routes calls without parsing what only the plugin understands.

pub mod agent;
pub mod alert;
pub mod chat;
pub mod ci;
pub mod connection;
pub mod event;
pub mod files;
pub mod format;
pub mod machines;
pub mod mask;
pub mod news;
pub mod program;
pub mod publisher;
pub mod report;
pub mod secrets;
pub mod sign_in;
pub mod storage;
pub mod studio;

use std::io::ErrorKind;

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::value::RawValue;
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncWrite, AsyncWriteExt};

/// Goes up when something that is there already changes its meaning, and never for what is added: whoever does not know a field,
/// an action, a kind, a method or a code does without it.
pub const PROTOCOL_VERSION: u32 = 1;
/// The oldest one that plugins can still speak.
pub const OLDEST_PROTOCOL: u32 = 1;

pub type Json = Box<RawValue>;
pub type SessionId = u64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Method {
    /// Negotiate the protocol version; answered with a [`Manifest`].
    Hello,
    /// Get ready for the sessions a [`Forecast`] announces.
    Prepare,
    /// Start an isolated session; answered with a [`SessionId`].
    Open,
    /// Run one action in a session.
    Call,
    /// End a session and release what it holds.
    Close,
    /// End the plugin.
    Shutdown,
    /// One that came later than this program. It is answered with `null`.
    #[serde(other)]
    Unknown,
}

impl Method {
    /// What the time of a request goes on if nothing more exact is known.
    pub fn phase(self) -> &'static str {
        match self {
            Self::Hello | Self::Prepare | Self::Open => phase::START,
            Self::Close | Self::Shutdown => phase::CLOSE,
            Self::Call | Self::Unknown => phase::UNEXPLAINED,
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Request {
    pub id: u64,
    pub method: Method,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<SessionId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub params: Option<Json>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Hello {
    pub protocol: u32,
}

/// What the engine expects to open soon, so slow preparation can happen before anyone waits for it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Forecast {
    /// None asks for no more than to have started.
    pub sessions: usize,
    /// How many of them are open at the same time.
    pub at_once: usize,
    /// What all of them are opened with, as far as it is known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub config: Option<Json>,
}

/// What a plugin sends: a reply when `id` is set, otherwise an event.
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Message {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<Json>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<PluginError>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<SessionId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<Json>,
    /// What the time of the action went on. A plugin that leaves it out works all the same.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub phases: Vec<Phase>,
}

/// A part of the time that something took, and why. Where two overlap, the one that began later counts, the shorter one if
/// they began together, and the first of two that are the same.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Phase {
    /// One of [`phase`].
    pub kind: String,
    /// Milliseconds since the plugin was asked.
    pub at: f64,
    pub ms: f64,
    /// What exactly, such as what was in the way. It is shown and kept, so it never has what a test typed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

/// The kinds of [`Phase`], by whose time it is.
pub mod phase {
    // The app's: it was not ready.
    /// It loads a page or a screen.
    pub const LOAD: &str = "load";
    /// The element is not there yet.
    pub const FIND: &str = "find";
    pub const VISIBLE: &str = "visible";
    pub const ENABLED: &str = "enabled";
    /// The element still moves.
    pub const STILL: &str = "still";
    /// Something else is in front of the element.
    pub const COVERED: &str = "covered";
    /// What a test expects is not so yet.
    pub const CONDITION: &str = "condition";
    /// It waits for an answer from a server.
    pub const REQUEST: &str = "request";
    /// It reacts to input, or runs a script or a command for the test.
    pub const HANDLE: &str = "handle";
    /// The detail when the app did not answer an action, which may have had no effect then. The step says so.
    pub const UNANSWERED: &str = "the app did not answer in time";

    // The test's.
    /// A pause of a fixed length.
    pub const SLEEP: &str = "sleep";
    /// The detail of the end of such a pause in which the app did not change any more.
    pub const UNCHANGED: &str = "nothing changed any more";
    /// Its own code.
    pub const CODE: &str = "code";

    /// A wait that ran out. It is the test's if the test passed all the same, and nobody's as long as the cause is not known.
    pub const LIMIT: &str = "limit";

    // Ours.
    /// Starting a browser, an app, a device or a service.
    pub const START: &str = "start";
    /// Closing it again.
    pub const CLOSE: &str = "close";
    pub const INPUT: &str = "input";
    /// Pictures, videos and traces.
    pub const EVIDENCE: &str = "evidence";
    /// The app was ready, and this was not seen or trusted yet.
    pub const NOTICE: &str = "notice";
    /// Everything else that is known to be ours.
    pub const ENGINE: &str = "engine";

    /// Nobody can say.
    pub const UNEXPLAINED: &str = "unexplained";
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Manifest {
    pub name: String,
    pub version: String,
    pub protocol: u32,
    /// What it is besides something to test, such as [`connection::KIND`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub kinds: Vec<String>,
    /// For a sandbox: what people read about it before a run.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub about: String,
    /// Variables of the environment that are for it alone, such as a token. An agent that works beside it, and the tests that prove
    /// its repair, do not get them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keeps: Vec<String>,
    /// What can be set where it is named. EveryTest then refuses everything else.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub options: Option<Vec<Setting>>,
    #[serde(default)]
    pub actions: Vec<Action>,
}

/// An option of a plugin.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Setting {
    pub name: String,
    #[serde(default)]
    pub description: String,
}

impl Manifest {
    /// Whether it has all of these options, or which one it does not have.
    pub fn accepts<'a>(&self, mut given: impl Iterator<Item = &'a String>) -> Result<(), PluginError> {
        let Some(known) = &self.options else { return Ok(()) };
        let names: Vec<_> = known.iter().map(|option| option.name.as_str()).collect();
        let Some(strange) = given.find(|name| !names.contains(&name.as_str())) else { return Ok(()) };
        let hint = match nearest(strange, &names) {
            Some(near) => format!("Did you mean \"{near}\"?"),
            None if names.is_empty() => "It has none.".to_owned(),
            None => format!("It has {}.", names.join(", ")),
        };
        Err(PluginError::invalid(format!("there is no option \"{strange}\". {hint}")))
    }

    /// What of it this program can use, or why it can use nothing.
    pub fn understood(mut self) -> Result<Self, String> {
        let theirs = self.protocol;
        if theirs > PROTOCOL_VERSION {
            return Err(format!(
                "it speaks version {theirs} of the protocol, and this EveryTest speaks {PROTOCOL_VERSION}. Update EveryTest"
            ));
        }
        if theirs < OLDEST_PROTOCOL {
            return Err(format!(
                "it speaks version {theirs} of the protocol, and this EveryTest needs {OLDEST_PROTOCOL} or later. Update the plugin"
            ));
        }
        self.actions.retain(|action| action.kind != ActionKind::Unknown);
        Ok(self)
    }
}

/// The one of `known` that somebody who wrote `word` most likely meant.
fn nearest<'a>(word: &str, known: &[&'a str]) -> Option<&'a str> {
    let distance = |other: &str| {
        let mut row: Vec<usize> = (0..=other.chars().count()).collect();
        for (i, one) in word.chars().enumerate() {
            let mut before = std::mem::replace(&mut row[0], i + 1);
            for (j, two) in other.chars().enumerate() {
                let changed = before + usize::from(!one.eq_ignore_ascii_case(&two));
                before = row[j + 1];
                row[j + 1] = changed.min(before + 1).min(row[j] + 1);
            }
        }
        row.last().copied().unwrap_or_default()
    };
    let (distance, near) = known.iter().map(|other| (distance(other), *other)).min()?;
    (distance <= (word.chars().count() / 3).max(1)).then_some(near)
}

/// One thing a plugin can do. Agents and the typed test API are generated from these.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Action {
    pub name: String,
    pub description: String,
    #[serde(default)]
    pub kind: ActionKind,
}

/// How a test uses an action. In a test, the plugin `x` is the fixture `x`, and its actions are the methods of that.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActionKind {
    /// Does something.
    #[default]
    Act,
    /// Answers something and changes nothing.
    Read,
    /// Says which part of the subject the actions after it are about. It is never called: the engine collects
    /// these as the [`Usage::target`] of the action that follows.
    Select,
    /// Checks something, waiting for it. `expect(fixture)` has it as a method.
    Expect,
    /// One that came later than this program.
    #[serde(other)]
    Unknown,
}

/// The parameters of an action that a test called as a method.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Usage {
    /// What was selected before, one narrowing the other.
    pub target: Vec<Selected>,
    /// What the test passed, without what has no JSON. A regular expression is `{ "regex": "…", "flags": "…" }`.
    pub args: Vec<serde_json::Value>,
    /// Whether an [`ActionKind::Expect`] should not be met.
    pub not: bool,
    /// How many milliseconds it may take.
    pub timeout: u64,
    /// What the test passed and JSON has no place for, here and in the target.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub lost: Vec<Lost>,
}

impl Usage {
    /// Refuses a lookup or a check that lost a part of what it looks for, as it would find too much.
    pub fn refuse_lost(&self, action: &str) -> Result<(), PluginError> {
        let has_options_only = ["toBeEmpty", "toExist"].contains(&action);
        let is_needed = |lost: &&Lost| {
            lost.action != action
                || lost.argument == 0 && !has_options_only && (lost.field.is_empty() || action.starts_with("to"))
        };
        self.lost.iter().find(is_needed).map_or(Ok(()), |lost| Err(lost.refused()))
    }
}

/// A value without JSON, such as `undefined`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Lost {
    /// The action that it was passed to.
    pub action: String,
    /// The position of the argument.
    pub argument: usize,
    /// Where it is in the argument, such as `items[0].name`. Empty if it is the argument itself.
    pub field: String,
    /// How a test writes it.
    pub value: String,
}

impl Lost {
    pub fn refused(&self) -> PluginError {
        let Self { action, field, value, .. } = self;
        let place = if field.is_empty() { String::new() } else { format!(" as \"{field}\"") };
        PluginError::invalid(format!("{action}() got {value}{place}, which fits nothing. Leave it out if it does not matter"))
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Selected {
    pub name: String,
    pub args: Vec<serde_json::Value>,
}

/// Actions by these names type their first argument, and may answer with [`Typed`].
pub const TYPING: &[&str] = &["fill", "paste", "submit", "type"];

/// What an action that types answers, for reports to leave out what nobody should read.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct Typed {
    /// Whether it went where a password goes.
    pub is_secret: bool,
}

/// The event that says where a text is about to go, as soon as that is known. It has a [`Destination`].
pub const TYPING_INTO: &str = "typing_into";

/// A step that fails or hangs has no [`Typed`]. With this its report can still show what is no secret.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Destination {
    /// All of what the action types.
    pub text: String,
    /// Whether that is where a password goes.
    pub is_secret: bool,
}

/// What a session begins with when a test asked for the fixture.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Setup {
    /// Where the project is.
    pub directory: std::path::PathBuf,
    /// The environment of the test.
    pub env: std::collections::HashMap<String, String>,
    /// The option `<name>Options` of the test.
    pub options: Option<Json>,
    /// How many milliseconds the test may take, if there is a limit.
    pub timeout: Option<u64>,
}

/// What the action [`VIEW`] answers: what there is to see, for the report of a failure.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct View {
    pub title: String,
    pub lines: Vec<String>,
    /// Where what the lines are about is on the screen: left, top, width and height.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub areas: Vec<Option<[f64; 4]>>,
    /// The size of the screen, by the same measure.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<[f64; 2]>,
}

/// An event by this name has a text that nobody should read, such as a password that the plugin made. It comes before the answer
/// that has it.
pub const SECRET: &str = "secret";

/// An action by this name is called when a test fails.
pub const VIEW: &str = "view";

/// An action by this name answers a PNG in base64. It is also called for the option `screenshot`.
pub const SCREENSHOT: &str = "screenshot";

/// An action by this name begins to film for the option `video`, with a [`Shot`] as its argument.
pub const FILM: &str = "film";

/// Ends that. With a path that lacks an extension it writes the video there, and answers the path with one.
pub const END_FILM: &str = "endFilm";

/// Whether a host, as addresses have it, is this computer. No proxy can lead there.
pub fn is_here(host: &str) -> bool {
    let bare = host.strip_prefix('[').and_then(|host| host.strip_suffix(']')).unwrap_or(host);
    bare.eq_ignore_ascii_case("localhost") || bare.parse::<std::net::IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

/// Only EveryTest calls these, and not a test.
pub fn is_internal(action: &str) -> bool {
    [VIEW, FILM, END_FILM].contains(&action)
}

/// How to film: the size of the video, unless the plugin knows best.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct Shot {
    pub width: Option<f64>,
    pub height: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    /// The condition was not met in time.
    Timeout,
    /// The request itself is wrong; retrying cannot help.
    Invalid,
    /// This plugin does not implement the action.
    Unsupported,
    /// The session or what it drives is gone.
    Closed,
    /// The plugin failed. A code that came later than this program counts as this one.
    #[serde(other)]
    Internal,
}

#[derive(Debug, Clone, Serialize, Deserialize, thiserror::Error)]
#[error("{message}")]
pub struct PluginError {
    pub code: ErrorCode,
    pub message: String,
}

impl PluginError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self { code, message: message.into() }
    }
    pub fn timeout(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::Timeout, message)
    }
    pub fn invalid(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::Invalid, message)
    }
    pub fn unsupported(action: &str) -> Self {
        Self::new(ErrorCode::Unsupported, format!("unsupported action `{action}`"))
    }
    pub fn closed(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::Closed, message)
    }
    pub fn internal(message: impl std::fmt::Display) -> Self {
        Self::new(ErrorCode::Internal, message.to_string())
    }
}

/// Serializes a value into a raw payload.
pub fn to_json<T: Serialize + ?Sized>(value: &T) -> Result<Json, PluginError> {
    serde_json::value::to_raw_value(value).map_err(PluginError::internal)
}

/// Parses a payload, treating a missing one as `null`.
pub fn from_json<T: DeserializeOwned>(json: Option<&RawValue>) -> Result<T, PluginError> {
    serde_json::from_str(json.map_or("null", RawValue::get)).map_err(|e| PluginError::invalid(format!("invalid parameters: {e}")))
}

/// Reads one frame; `None` at end of stream, also if that cuts a frame off. `buffer` is reused between calls.
pub async fn read_frame<T, R>(reader: &mut R, buffer: &mut String) -> std::io::Result<Option<T>>
where
    T: DeserializeOwned,
    R: AsyncBufRead + Unpin,
{
    buffer.clear();
    match reader.read_line(buffer).await {
        // Whoever ends without having read everything resets the connection on Linux.
        Err(error) if error.kind() == ErrorKind::ConnectionReset => return Ok(None),
        read => read?,
    };
    if !buffer.ends_with('\n') {
        return Ok(None);
    }
    serde_json::from_str(buffer).map(Some).map_err(std::io::Error::other)
}

/// Writes one frame and flushes it.
pub async fn write_frame<T, W>(writer: &mut W, frame: &T) -> std::io::Result<()>
where
    T: Serialize,
    W: AsyncWrite + Unpin,
{
    let mut line = serde_json::to_vec(frame)?;
    line.push(b'\n');
    writer.write_all(&line).await?;
    writer.flush().await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_this_computer() {
        for host in ["localhost", "LOCALHOST", "127.0.0.1", "127.8.0.1", "[::1]", "::1"] {
            assert!(is_here(host), "{host}");
        }
        for host in ["localhost.acme.com", "192.168.0.1", "0.0.0.0", "[::2]", ""] {
            assert!(!is_here(host), "{host}");
        }
    }

    #[tokio::test]
    async fn frames_round_trip_without_touching_payloads() {
        let payload = r#"{"n":1.0,"s":"a\nb"}"#;
        let request = Request {
            id: 7,
            method: Method::Call,
            session: Some(3),
            action: Some("click".into()),
            params: Some(RawValue::from_string(payload.into()).unwrap()),
        };
        let mut bytes = Vec::new();
        write_frame(&mut bytes, &request).await.unwrap();
        assert_eq!(bytes.iter().filter(|b| **b == b'\n').count(), 1);

        let mut reader = bytes.as_slice();
        let mut buffer = String::new();
        let back: Request = read_frame(&mut reader, &mut buffer).await.unwrap().unwrap();
        assert_eq!((back.id, back.method, back.session), (7, Method::Call, Some(3)));
        assert_eq!(back.params.unwrap().get(), payload);
        assert!(read_frame::<Request, _>(&mut reader, &mut buffer).await.unwrap().is_none());
    }

    #[test]
    fn what_came_later_ends_nothing() {
        let request: Request = serde_json::from_str(r#"{"id":1,"method":"pause","reason":"new"}"#).unwrap();
        assert_eq!(request.method, Method::Unknown);
        let message: Message = serde_json::from_str(r#"{"id":1,"error":{"code":"busy","message":"later","after":5}}"#).unwrap();
        let error = message.error.unwrap();
        assert_eq!((error.code, error.message.as_str()), (ErrorCode::Internal, "later"));
        for (code, text) in [(ErrorCode::Internal, r#""internal""#), (ErrorCode::Timeout, r#""timeout""#)] {
            assert_eq!(serde_json::to_string(&code).unwrap(), text);
            assert_eq!(serde_json::from_str::<ErrorCode>(text).unwrap(), code);
        }
    }

    #[test]
    fn a_manifest_is_used_as_far_as_it_is_known() {
        let read = |protocol: u32| {
            let text = format!(
                r#"{{"name":"a","version":"1","protocol":{protocol},"kinds":["later"],"icon":"new","actions":[
                    {{"name":"rows","kind":"read","description":"","since":2}},{{"name":"watch","kind":"stream","description":""}}]}}"#
            );
            serde_json::from_str::<Manifest>(&text).unwrap().understood()
        };
        let names: Vec<_> = read(PROTOCOL_VERSION).unwrap().actions.into_iter().map(|action| action.name).collect();
        assert_eq!(names, ["rows"]);
        assert!(read(OLDEST_PROTOCOL).is_ok());
        assert!(read(PROTOCOL_VERSION + 1).unwrap_err().ends_with("Update EveryTest"));
        assert!(read(OLDEST_PROTOCOL - 1).unwrap_err().ends_with("Update the plugin"));
    }

    #[test]
    fn an_option_that_is_not_there_is_refused_with_the_one_that_was_meant() {
        let manifest = |options: &str| -> Manifest {
            serde_json::from_str(&format!(r#"{{"name":"a","version":"1","protocol":1{options}}}"#)).unwrap()
        };
        let refused =
            |options: &str, given: &str| manifest(options).accepts([given.to_owned()].iter()).map_err(|error| error.message);
        let some = r#","options":[{"name":"channel"},{"name":"webhook"}]"#;
        assert_eq!(refused(some, "channel"), Ok(()));
        assert_eq!(refused(some, "chanel").unwrap_err(), "there is no option \"chanel\". Did you mean \"channel\"?");
        assert_eq!(refused(some, "file").unwrap_err(), "there is no option \"file\". It has channel, webhook.");
        assert_eq!(refused(r#","options":[]"#, "file").unwrap_err(), "there is no option \"file\". It has none.");
        assert_eq!(refused("", "file"), Ok(()));
    }

    #[tokio::test]
    async fn a_frame_that_was_cut_off_is_the_end() {
        let mut reader = &b"{\"id\":7,\"met"[..];
        assert!(read_frame::<Request, _>(&mut reader, &mut String::new()).await.unwrap().is_none());
    }
}
