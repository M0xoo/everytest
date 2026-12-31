//! Drives the built plugin the way the engine does, with programs that Windows has.
#![cfg(windows)]

use std::{
    fs,
    io::{BufRead, BufReader, Write},
    os::windows::process::CommandExt,
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    time::{Duration, Instant},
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
        Self::start_with(0)
    }

    fn start_with(flags: u32) -> Self {
        let mut command = Command::new(env!("CARGO_BIN_EXE_everytest-terminal"));
        command.creation_flags(flags);
        let mut process = command.stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        let input = process.stdin.take().unwrap();
        let output = BufReader::new(process.stdout.take().unwrap());
        Self { process, input, output, next: 0 }
    }

    fn request(&mut self, mut request: Value) -> Result<Value, String> {
        self.next += 1;
        request["id"] = json!(self.next);
        writeln!(self.input, "{request}").unwrap();
        loop {
            let mut line = String::new();
            assert!(self.output.read_line(&mut line).unwrap() > 0, "the plugin stopped");
            let mut message: Value = serde_json::from_str(&line).unwrap();
            if message["id"] == json!(self.next) {
                return if message["error"].is_null() { Ok(message["result"].take()) } else { Err(message["error"].to_string()) };
            }
        }
    }

    fn open(&mut self, options: Value) -> Terminal<'_> {
        let env: serde_json::Map<_, _> = std::env::vars().map(|(name, value)| (name, value.into())).collect();
        let setup = json!({ "directory": std::env::temp_dir(), "env": env, "options": options });
        let session = self.request(json!({ "method": "open", "params": setup })).unwrap();
        Terminal { plugin: self, session }
    }
}

struct Terminal<'a> {
    plugin: &'a mut Plugin,
    session: Value,
}

impl Terminal<'_> {
    fn call(&mut self, action: &str, args: Value) -> Result<Value, String> {
        self.on(json!([]), action, args)
    }

    fn on(&mut self, target: Value, action: &str, args: Value) -> Result<Value, String> {
        let params = json!({ "target": target, "args": args, "timeout": 15_000 });
        self.plugin.request(json!({ "method": "call", "session": self.session, "action": action, "params": params }))
    }

    fn sees(&mut self, text: &str) {
        if let Err(error) = self.on(json!([{ "name": "getByText", "args": [text] }]), "toBeVisible", json!([])) {
            panic!("no {text:?}: {error}\n{:?}", self.output());
        }
    }

    fn code(&mut self) -> i64 {
        self.call("waitForExit", json!([])).unwrap().as_i64().unwrap()
    }

    fn output(&mut self) -> String {
        self.call("output", json!([])).unwrap().as_str().unwrap().to_owned()
    }

    fn close(self) {
        self.plugin.request(json!({ "method": "close", "session": self.session })).unwrap();
    }
}

/// How many programs call this address, which only one test does.
fn callers(address: &str) -> usize {
    let list = "Get-CimInstance Win32_Process -Filter \"Name = 'PING.EXE'\" | ForEach-Object { $_.CommandLine }";
    let said = Command::new("powershell").args(["-NoProfile", "-Command", list]).output().unwrap();
    String::from_utf8_lossy(&said.stdout).matches(address).count()
}

fn wait_for(what: &str, mut check: impl FnMut() -> bool) {
    let start = Instant::now();
    while !check() {
        assert!(start.elapsed() < Duration::from_secs(20), "{what}");
    }
}

#[test]
fn keeps_all_that_was_printed_and_the_exit_code() {
    let mut plugin = Plugin::start();
    let mut quickest = Duration::MAX;
    for _ in 0..20 {
        let mut terminal = plugin.open(Value::Null);
        let start = Instant::now();
        terminal.call("run", json!(["(for /l %i in (1,1,100) do @echo %i) & exit 3"])).unwrap();
        assert_eq!(terminal.code(), 3);
        quickest = quickest.min(start.elapsed());
        let expected: Vec<_> = (1..=100).map(|line| line.to_string()).collect();
        assert_eq!(terminal.output().lines().collect::<Vec<_>>(), expected);
        terminal.close();
    }
    // It knows that this was all, and does not just wait a while for more.
    assert!(quickest < Duration::from_millis(100), "{quickest:?}");
}

#[test]
fn asks_and_is_answered() {
    let mut plugin = Plugin::start();
    let mut terminal = plugin.open(Value::Null);
    terminal.call("run", json!(["set /p name=Name? & call echo Hello %name%"])).unwrap();
    terminal.sees("Name?");
    terminal.call("submit", json!(["Zoë"])).unwrap();
    terminal.sees("Hello Zoë");
    assert_eq!(terminal.code(), 0);
}

#[test]
fn powershell_has_colours_and_can_be_photographed() {
    let mut plugin = Plugin::start();
    let mut terminal = plugin.open(Value::Null);
    let script =
        "$e = [char]27; Write-Host -ForegroundColor Red plain; Write-Host \"$e[1;32mbold$e[0m $e[38;2;1;2;3mexact$e[0m\"";
    terminal.call("run", json!([["powershell", "-NoProfile", "-Command", script]])).unwrap();
    assert_eq!(terminal.code(), 0);
    for (text, style) in [
        ("plain", json!({ "color": "bright red" })),
        ("bold", json!({ "color": "green", "bold": true })),
        ("exact", json!({ "color": "#010203", "bold": false })),
    ] {
        terminal.on(json!([{ "name": "getByText", "args": [text] }]), "toHaveStyle", json!([style])).unwrap();
    }
    assert!(terminal.call("screenshot", json!([])).unwrap().as_str().unwrap().starts_with("iVBORw0KGgo"));
}

#[test]
fn a_shell_is_resized_and_its_program_interrupted() {
    let mut plugin = Plugin::start();
    let mut terminal = plugin.open(json!({ "columns": 90, "rows": 20 }));
    terminal.call("run", json!([["cmd", "/d", "/k", "prompt $G$S"]])).unwrap();
    terminal.sees("> ");
    terminal.call("submit", json!(["mode con | findstr Columns"])).unwrap();
    terminal.on(json!([{ "name": "getByText", "args": [{ "regex": "Columns: +90" }] }]), "toBeVisible", json!([])).unwrap();
    terminal.call("resize", json!([{ "columns": 70 }])).unwrap();
    terminal.call("submit", json!(["mode con | findstr Columns"])).unwrap();
    terminal.on(json!([{ "name": "getByText", "args": [{ "regex": "Columns: +70" }] }]), "toBeVisible", json!([])).unwrap();
    terminal.call("submit", json!(["ping -n 600 127.0.0.31"])).unwrap();
    terminal.sees("Reply from");
    terminal.call("press", json!(["Control+c"])).unwrap();
    terminal.sees("Control-C");
    terminal.call("submit", json!(["exit 7"])).unwrap();
    assert_eq!(terminal.code(), 7);
}

#[test]
fn programs_can_be_interrupted_whoever_started_us() {
    // Programs in a new group ignore Control+C, and so does what they start.
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x200;
    let mut plugin = Plugin::start_with(CREATE_NEW_PROCESS_GROUP);
    let mut terminal = plugin.open(Value::Null);
    terminal.call("run", json!([["ping", "-n", "600", "127.0.0.35"]])).unwrap();
    terminal.sees("Reply from");
    terminal.call("press", json!(["Control+c"])).unwrap();
    terminal.code();
    assert!(terminal.output().contains("Control-C"));
}

#[test]
fn ends_a_program_with_all_that_it_started() {
    let mut plugin = Plugin::start();
    let mut terminal = plugin.open(Value::Null);
    let ping = "ping -n 600 127.0.0.32";
    terminal.call("run", json!([format!("start /b {ping} & {ping}")])).unwrap();
    wait_for("both start", || callers("127.0.0.32") == 2);
    let refused = terminal.call("kill", json!(["SIGINT"])).unwrap_err();
    assert!(refused.contains("Control+c"), "{refused}");
    terminal.call("kill", json!([])).unwrap();
    assert_eq!(terminal.code(), 143);
    assert_eq!(callers("127.0.0.32"), 0);

    terminal.call("run", json!([ping])).unwrap();
    wait_for("it starts", || callers("127.0.0.32") == 1);
    terminal.close();
    assert_eq!(callers("127.0.0.32"), 0);
}

#[test]
fn nothing_outlives_a_plugin_that_is_killed() {
    let mut plugin = Plugin::start();
    let mut terminal = plugin.open(Value::Null);
    // The first gets a console of its own, so it does not end with ours.
    terminal.call("run", json!(["start /min ping -n 600 127.0.0.33 & ping -n 600 127.0.0.33"])).unwrap();
    wait_for("both start", || callers("127.0.0.33") == 2);
    plugin.process.kill().unwrap();
    plugin.process.wait().unwrap();
    wait_for("both end", || callers("127.0.0.33") == 0);
}

#[test]
fn programs_in_the_background_go_on() {
    let mut plugin = Plugin::start();
    let mut terminal = plugin.open(Value::Null);
    terminal.call("run", json!(["start /b ping -n 4 127.0.0.34 & echo first & exit 5"])).unwrap();
    assert_eq!(terminal.code(), 5);
    assert!(terminal.output().contains("first"));
    assert!(!terminal.output().contains("Lost = 0"));
    terminal.sees("Lost = 0");
}

#[test]
fn finds_programs_as_the_test_sees_them() {
    let folder = std::env::temp_dir().join(format!("everytest terminal ź {}", std::process::id()));
    fs::create_dir_all(&folder).unwrap();
    fs::copy(r"C:\Windows\System32\where.exe", folder.join("everytest-where.exe")).unwrap();
    fs::write(folder.join("everytest-script.cmd"), "@echo from %1").unwrap();
    let mut plugin = Plugin::start();
    let path = format!("{};{}", folder.display(), std::env::var("PATH").unwrap());
    let mut terminal = plugin.open(json!({ "cwd": folder, "env": { "PATH": path } }));

    terminal.call("run", json!([["everytest-where", "everytest-script"]])).unwrap();
    assert_eq!(terminal.code(), 0);
    assert!(terminal.output().contains("everytest-script.cmd"));
    terminal.call("run", json!([["./everytest-where", "/q", "cmd"]])).unwrap();
    assert_eq!(terminal.code(), 0);

    let refused = terminal.call("run", json!([["everytest-script", "me"]])).unwrap_err();
    assert!(refused.contains("is a script for cmd.exe"), "{refused}");
    let said = terminal.call("exec", json!(["everytest-script me"])).unwrap();
    assert_eq!(said, json!({ "stdout": "from me\r\n", "stderr": "", "exitCode": 0 }));
    let refused = terminal.call("run", json!([["everytest-nothing"]])).unwrap_err();
    assert!(refused.contains("cannot run everytest-nothing: there is no such program"), "{refused}");
    terminal.close();
    fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn a_command_without_a_terminal() {
    let mut plugin = Plugin::start();
    let mut terminal = plugin.open(Value::Null);
    let said = terminal.call("exec", json!(["findstr in & (echo oops)>&2 & exit 2", { "input": "in\r\nout\r\n" }])).unwrap();
    assert_eq!(said, json!({ "stdout": "in\r\n", "stderr": "oops\r\n", "exitCode": 2 }));
    let refused = terminal.call("exec", json!(["echo a\necho b"])).unwrap_err();
    assert!(refused.contains("single line"), "{refused}");
}
