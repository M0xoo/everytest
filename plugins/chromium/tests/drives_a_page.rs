//! Drives the built plugin the way the engine does: over its own stdin and stdout.

use std::{
    io::{BufRead, BufReader, Write},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
};

use serde_json::{Value, json};

struct Plugin {
    process: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    next: u64,
}

impl Plugin {
    fn start() -> Self {
        let mut process =
            Command::new(env!("CARGO_BIN_EXE_everytest-chromium")).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        let input = process.stdin.take().unwrap();
        let output = BufReader::new(process.stdout.take().unwrap());
        Self { process, input, output, next: 0 }
    }

    fn request(&mut self, mut request: Value) -> Result<Value, Value> {
        self.next += 1;
        request["id"] = json!(self.next);
        writeln!(self.input, "{request}").unwrap();
        loop {
            let mut line = String::new();
            assert!(self.output.read_line(&mut line).unwrap() > 0, "the plugin stopped");
            let mut message: Value = serde_json::from_str(&line).unwrap();
            if message["id"] == json!(self.next) {
                return if message["error"].is_null() { Ok(message["result"].take()) } else { Err(message["error"].take()) };
            }
        }
    }

    fn open(&mut self) -> u64 {
        self.request(json!({ "method": "open", "params": { "viewport": { "width": 800, "height": 600 } } }))
            .unwrap()
            .as_u64()
            .unwrap()
    }

    fn call(&mut self, session: u64, action: &str, mut params: Value) -> Result<Value, Value> {
        if params["timeout"].is_null() {
            params["timeout"] = json!(5000);
        }
        self.request(json!({ "method": "call", "session": session, "action": action, "params": params }))
    }
}

impl Drop for Plugin {
    fn drop(&mut self) {
        let _ = writeln!(self.input, "{}", json!({ "id": 0, "method": "shutdown" }));
        let _ = self.process.wait();
    }
}

fn page(html: &str) -> Value {
    json!({ "url": format!("data:text/html,{html}") })
}

fn role(role: &str, name: &str) -> Value {
    json!([{ "kind": "role", "role": role, "name": name }])
}

#[test]
fn clicks_types_and_waits_for_the_result() {
    let mut plugin = Plugin::start();
    let manifest = plugin.request(json!({ "method": "hello", "params": { "protocol": 1 } })).unwrap();
    assert_eq!(manifest["name"], "chromium");

    let session = plugin.open();
    let html = "<label>Name <input id=n></label><button onclick=\"setTimeout(()=>o.textContent='Hi '+n.value,80)\">Greet</button><p id=o></p>";
    plugin.call(session, "goto", page(html)).unwrap();
    plugin.call(session, "fill", json!({ "target": [{ "kind": "label", "value": "Name" }], "text": "Sam" })).unwrap();
    plugin.call(session, "click", json!({ "target": role("button", "greet") })).unwrap();
    let greeted =
        json!({ "target": [{ "kind": "css", "value": "#o" }], "matcher": "toHaveText", "expected": "Hi Sam", "not": false });
    plugin.call(session, "expect", greeted).unwrap();
}

#[test]
fn explains_why_a_click_cannot_happen() {
    let mut plugin = Plugin::start();
    let session = plugin.open();
    let html = "<button>Pay</button><div style='position:fixed;inset:0' id=veil></div>";
    plugin.call(session, "goto", page(html)).unwrap();
    let error = plugin.call(session, "click", json!({ "target": role("button", "Pay"), "timeout": 200 })).unwrap_err();
    assert_eq!(error["code"], "timeout");
    let message = error["message"].as_str().unwrap();
    assert!(message.contains("is covered by") && message.contains("veil"), "{message}");

    plugin.call(session, "goto", page("<button>A</button><button>A</button>")).unwrap();
    let error = plugin.call(session, "click", json!({ "target": role("button", "A") })).unwrap_err();
    assert_eq!(error["code"], "invalid");
    assert!(error["message"].as_str().unwrap().contains("resolved to 2 elements"));
}

#[test]
fn follows_a_click_into_the_next_document() {
    let mut plugin = Plugin::start();
    let session = plugin.open();
    let next = "data:text/html,<title>Two</title><h1>Second</h1>";
    // Pages may not send themselves to a data: address, but a file may link to another.
    let directory = std::env::temp_dir().join(format!("everytest-test-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::write(directory.join("two.html"), next.trim_start_matches("data:text/html,")).unwrap();
    std::fs::write(directory.join("one.html"), "<h1>First</h1><a href=two.html>Next</a>").unwrap();
    plugin.call(session, "goto", json!({ "url": format!("file://{}/one.html", directory.display()) })).unwrap();
    plugin.call(session, "click", json!({ "target": role("link", "Next") })).unwrap();
    // The old heading must be out of reach as soon as the click returns.
    assert_eq!(plugin.call(session, "read", json!({ "target": role("heading", "First"), "property": "count" })).unwrap(), 0);
    let title = json!({ "matcher": "toHaveTitle", "expected": "Two", "not": false });
    plugin.call(session, "expect", title).unwrap();
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn sessions_share_nothing() {
    let mut plugin = Plugin::start();
    let directory = std::env::temp_dir().join(format!("everytest-isolation-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::write(directory.join("page.html"), "<p>x</p>").unwrap();
    let address = json!({ "url": format!("file://{}/page.html", directory.display()) });
    let visit = "() => { const n = Number(localStorage.n ?? 0) + 1; localStorage.n = n; return n }";
    for _ in 0..3 {
        let session = plugin.open();
        plugin.call(session, "goto", address.clone()).unwrap();
        assert_eq!(plugin.call(session, "evaluate", json!({ "function": visit })).unwrap(), 1);
        plugin.request(json!({ "method": "close", "session": session })).unwrap();
    }
    std::fs::remove_dir_all(directory).unwrap();
}
