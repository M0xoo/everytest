//! What a plugin has to do that shows web pages to tests.

use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    path::Path,
    thread,
};

use base64::{Engine, prelude::BASE64_STANDARD};
use everytest_engine::{Error, Result};
use everytest_protocol::{ErrorCode, Method, PluginError, SessionId};
use serde_json::{Map, Value, json};
use tokio::time::{Duration, Instant, timeout};

use super::{Checked, Checks, SOON, later, options_of};
use crate::plugin::Plugin;

pub const KIND: &str = "browser";

/// A browser may have to start first.
const START: Duration = Duration::from_secs(60);
/// How long a step gets that cannot work, and how much later its answer may come.
const SHORT: Duration = Duration::from_millis(500);
const LATE: Duration = Duration::from_secs(5);
/// How long the page takes to show what a click brings.
const SHOWS_AFTER: u32 = 300;

type Answer = std::result::Result<Value, PluginError>;

/// A session with its page.
struct Tab<'a> {
    plugin: &'a Plugin,
    session: SessionId,
}

/// Sees whether tests can use a plugin as their browser, and answers whether they can.
pub async fn examine(program: &Path, name: &str, options: &Map<String, Value>) -> Result<bool> {
    let plugin = Plugin::start(program, name).await?;
    let site = serve().map_err(|source| Error::Io { context: "cannot serve a page to try".into(), source })?;
    let mut checks = Checks { are_fine: true };
    checks.tell("says which options it has", options_of(&plugin.manifest));
    match Tab::open(&plugin, options).await {
        Err(problem) => checks.tell("opens a page", Err(problem)),
        Ok(tab) => {
            let loaded = tab.goto(&site).await;
            let is_there = loaded.is_ok();
            checks.tell("opens a page", loaded);
            if is_there {
                checks.tell("fills in a field and clicks a button", tab.greet().await);
                checks.tell("waits for what comes later", tab.waits().await);
                checks.tell("fails a check that does not hold, when its time is over", tab.gives_up().await);
                checks.tell("does not click what is covered", tab.covered().await);
                checks.tell("does not choose between two that fit", tab.many().await);
                checks.tell("runs a function in the page", tab.evaluate().await);
                checks.tell("takes a picture", tab.picture().await);
                checks.tell("keeps two tests apart", tab.apart(options, &site).await);
            }
            checks.tell("refuses an action it does not know", tab.stranger().await);
            checks.tell("closes", super::close(&plugin, tab.session).await);
        }
    }
    checks.tell("works with an EveryTest that came later", later(&plugin).await);
    let ended = plugin.hang_up(SOON).await;
    checks.tell("ends when its stdin does", ended.then(String::new).ok_or_else(|| "it still runs after 10 s".to_owned()));
    Ok(checks.are_fine)
}

fn css(selector: &str) -> Value {
    json!([{ "kind": "css", "value": selector }])
}

fn button(name: &str) -> Value {
    json!([{ "kind": "role", "role": "button", "name": name }])
}

impl<'a> Tab<'a> {
    async fn open(plugin: &'a Plugin, options: &Map<String, Value>) -> std::result::Result<Self, String> {
        let mut config = options.clone();
        config.insert("settings".into(), json!({ "viewport": { "width": 800, "height": 600 } }));
        let opened = timeout(START, plugin.open(&config)).await;
        let opened = opened.map_err(|_| format!("`open` was not answered within {} s", START.as_secs()))?;
        opened.map(|(session, _)| Self { plugin, session }).map_err(|error| format!("`open` failed: {error}"))
    }

    async fn call(&self, action: &str, mut params: Value, limit: Duration) -> std::result::Result<Answer, String> {
        params["timeout"] = json!(limit.as_millis() as u64);
        let asked = self.plugin.ask(Method::Call, Some(self.session), Some(action), &params);
        let answer = timeout(limit + LATE, asked).await;
        let answer = answer.map_err(|_| format!("`{action}` was not answered {} s after its time was over", LATE.as_secs()))?;
        Ok(answer.and_then(|answer| {
            let read = answer.map_or(Ok(Value::Null), |answer| serde_json::from_str(answer.get()));
            read.map_err(PluginError::internal)
        }))
    }

    async fn ask(&self, action: &str, params: Value) -> std::result::Result<Value, String> {
        self.call(action, params, SOON).await?.map_err(|error| format!("`{action}` failed: {error}"))
    }

    async fn shows(&self, selector: &str, text: &str) -> std::result::Result<(), String> {
        let expected = json!({ "target": css(selector), "matcher": "toHaveText", "expected": text, "not": false });
        self.ask("expect", expected).await.map(drop)
    }

    async fn text(&self, selector: &str) -> std::result::Result<Value, String> {
        self.ask("evaluate", json!({ "function": format!("() => document.querySelector('{selector}').textContent") })).await
    }

    /// Asks for something that must fail with this code, not before its time is over if that is `Timeout`.
    async fn refuses(&self, action: &str, params: Value, code: ErrorCode) -> Checked {
        let began = Instant::now();
        match self.call(action, params, SHORT).await? {
            Ok(_) => Err(format!("`{action}` was answered as if it had worked")),
            Err(error) if error.code != code => {
                Err(format!("`{action}` was answered with the code {:?} and not {code:?}: {error}", error.code))
            }
            Err(_) if code == ErrorCode::Timeout && began.elapsed() < SHORT / 2 => {
                Err(format!("`{action}` gave up after {} ms of {}", began.elapsed().as_millis(), SHORT.as_millis()))
            }
            Err(_) => Ok(String::new()),
        }
    }

    async fn goto(&self, site: &str) -> Checked {
        self.ask("goto", json!({ "url": site })).await?;
        match self.ask("title", json!({})).await? {
            title if title == "Shop" => Ok(String::new()),
            title => Err(format!("the title of the page is \"Shop\", and `title` answered {title}")),
        }
    }

    async fn greet(&self) -> Checked {
        self.ask("fill", json!({ "target": [{ "kind": "label", "value": "Name" }], "text": "Ada" })).await?;
        self.ask("click", json!({ "target": button("Greet") })).await?;
        self.shows("#greeting", "Hello Ada").await?;
        Ok(String::new())
    }

    async fn waits(&self) -> Checked {
        self.ask("click", json!({ "target": button("Later") })).await?;
        self.shows("#later", "Here it is").await?;
        Ok(String::new())
    }

    async fn gives_up(&self) -> Checked {
        let wrong = json!({ "target": css("#greeting"), "matcher": "toHaveText", "expected": "Hello Bob", "not": false });
        self.refuses("expect", wrong, ErrorCode::Timeout).await
    }

    async fn covered(&self) -> Checked {
        self.refuses("click", json!({ "target": button("Pay") }), ErrorCode::Timeout).await?;
        match self.text("#paid").await? {
            text if text == "" => Ok(String::new()),
            _ => Err("the button was clicked, although something lies over it".into()),
        }
    }

    async fn many(&self) -> Checked {
        self.refuses("click", json!({ "target": button("Twin") }), ErrorCode::Invalid).await
    }

    async fn evaluate(&self) -> Checked {
        let sum = json!({ "function": "(numbers) => ({ sum: numbers[0] + numbers[1] })", "argument": [2, 3] });
        match self.ask("evaluate", sum).await? {
            answer if answer == json!({ "sum": 5 }) => Ok(String::new()),
            answer => Err(format!("a function that answers {{\"sum\":5}} was answered with {answer}")),
        }
    }

    async fn picture(&self) -> Checked {
        let answer = self.ask("screenshot", json!({})).await?;
        let bytes = answer["data"].as_str().and_then(|text| BASE64_STANDARD.decode(text).ok()).unwrap_or_default();
        let is_png = bytes.starts_with(b"\x89PNG\r\n\x1a\n");
        is_png.then(String::new).ok_or_else(|| "`screenshot` has to answer {\"data\": …} with a PNG in base64".into())
    }

    /// What one test leaves in the browser, another must not find.
    async fn apart(&self, options: &Map<String, Value>, site: &str) -> Checked {
        let leave = "() => { document.cookie = 'who=ada'; localStorage.setItem('who', 'ada'); }";
        self.ask("evaluate", json!({ "function": leave })).await?;
        let other = Tab::open(self.plugin, options).await?;
        let found = async {
            other.goto(site).await?;
            let found = "() => document.cookie + (localStorage.getItem('who') || '')";
            other.ask("evaluate", json!({ "function": found })).await
        };
        let found = found.await;
        super::close(self.plugin, other.session).await?;
        match found? {
            nothing if nothing == "" => Ok(String::new()),
            found => Err(format!("a second session found what the first one stored: {found}")),
        }
    }

    async fn stranger(&self) -> Checked {
        self.refuses("fly", json!({}), ErrorCode::Unsupported).await
    }
}

/// The page that all of this happens in, at an address of its own.
fn serve() -> std::io::Result<String> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let address = format!("http://{}/", listener.local_addr()?);
    // It ends with the command.
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            thread::spawn(move || answer(stream));
        }
    });
    Ok(address)
}

fn answer(mut stream: TcpStream) -> std::io::Result<()> {
    let mut asked: Vec<u8> = Vec::new();
    let mut part = [0; 1024];
    while !asked.windows(4).any(|end| end == b"\r\n\r\n") {
        match stream.read(&mut part)? {
            0 => return Ok(()),
            read => asked.extend(&part[..read]),
        }
    }
    let page = format!(
        "<!doctype html><title>Shop</title><label>Name <input id=name></label>\
         <button onclick=\"greeting.textContent = 'Hello ' + document.getElementById('name').value\">Greet</button><p id=greeting></p>\
         <button onclick=\"setTimeout(() => later.textContent = 'Here it is', {SHOWS_AFTER})\">Later</button><p id=later></p>\
         <div style=\"position:relative;width:200px;height:40px\"><button onclick=\"paid.textContent = 'paid'\">Pay</button>\
         <div style=\"position:absolute;inset:0;background:#ccc\"></div></div><p id=paid></p>\
         <button>Twin</button><button>Twin</button>"
    );
    let head = "HTTP/1.1 200 OK\r\ncontent-type: text/html\r\nconnection: close";
    write!(stream, "{head}\r\ncontent-length: {}\r\n\r\n{page}", page.len())
}
