//! Drives the built plugin the way the engine does: over its own stdin and stdout.

use std::{
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

#[cfg(target_os = "linux")]
use std::{io::Read, net::TcpStream, os::fd::AsRawFd};

use serde_json::{Value, json};

struct Plugin {
    process: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    next: u64,
}

impl Plugin {
    fn start() -> Self {
        Self::start_with("")
    }

    fn start_with(flags: &str) -> Self {
        Self::start_in(&[("EVERYTEST_CHROMIUM_FLAGS", flags)])
    }

    fn start_in(environment: &[(&str, &str)]) -> Self {
        let mut process = Command::new(env!("CARGO_BIN_EXE_everytest-chromium"))
            .envs(environment.iter().copied())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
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
        self.request(json!({ "method": "open", "params": { "settings": { "viewport": { "width": 800, "height": 600 } } } }))
            .unwrap()
            .as_u64()
            .unwrap()
    }

    fn open_shared(&mut self) -> u64 {
        self.request(json!({ "method": "open", "params": { "isolate": false } })).unwrap().as_u64().unwrap()
    }

    fn close(&mut self, session: u64) {
        self.request(json!({ "method": "close", "session": session })).unwrap();
    }

    fn evaluate(&mut self, session: u64, function: &str) -> Value {
        self.call(session, "evaluate", json!({ "function": function })).unwrap()
    }

    fn call(&mut self, session: u64, action: &str, mut params: Value) -> Result<Value, Value> {
        if params["timeout"].is_null() {
            // Only what never comes takes as long. Windows needs up to 16 s to clear away a browser that was killed.
            params["timeout"] = json!(30_000);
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
fn scripts_styles_and_the_title_are_no_text() {
    let mut plugin = Plugin::start();
    let session = plugin.open();
    let html = "<title>sold</title><style>.sold{}</style><p>Soon</p><script>'sold'</script>";
    plugin.call(session, "goto", page(html)).unwrap();
    let target = json!([{ "kind": "text", "value": "sold" }]);
    let error = plugin.call(session, "wait_for", json!({ "target": target, "state": "attached", "timeout": 200 })).unwrap_err();
    assert_eq!(error["code"], "timeout");
    let body =
        json!({ "target": [{ "kind": "css", "value": "body" }], "matcher": "toHaveText", "expected": "Soon", "not": false });
    plugin.call(session, "expect", body).unwrap();
}

#[test]
fn waits_for_a_text_while_the_document_is_empty() {
    let mut plugin = Plugin::start();
    let session = plugin.open();
    plugin.call(session, "goto", page("<p>sold</p>")).unwrap();
    let empty = "() => { const all = document.documentElement; all.remove(); setTimeout(() => document.append(all), 300) }";
    plugin.evaluate(session, empty);
    let target = json!([{ "kind": "text", "value": "sold" }]);
    plugin.call(session, "wait_for", json!({ "target": target, "state": "visible" })).unwrap();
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
fn a_click_waits_until_the_element_stands_still() {
    let mut plugin = Plugin::start();
    let html = "<div style='transition: all 500ms'><button style='transition: all 500ms' \
                onclick=\"o.textContent=document.getAnimations().length\">Pay</button></div><p id=o>-</p>";
    for (what, begin) in [
        ("the element", "button.style.transform = 'translate(300px, 200px)'"),
        ("what it is in", "button.parentElement.style.transform = 'translate(300px, 200px)'"),
        ("its size", "button.style.width = '300px'"),
        ("its place, with its color", "button.style.color = 'red'; button.style.marginLeft = '300px'"),
        ("a script's animation", "button.animate([{ transform: 'translateX(300px)' }, { transform: 'none' }], 500)"),
        ("something unknown", "button.animate([{ '--gap': '1px' }, { '--gap': '9px' }], 500)"),
        (
            "what begins during the wait",
            "button.disabled = true; \
             setTimeout(() => { button.disabled = false; button.style.transform = 'translate(300px, 200px)'; }, 200)",
        ),
    ] {
        let session = plugin.open();
        plugin.call(session, "goto", page(html)).unwrap();
        let begin =
            format!("() => {{ const button = document.querySelector('button'); button.getBoundingClientRect(); {begin}; }}");
        plugin.call(session, "evaluate", json!({ "function": begin })).unwrap();
        plugin.call(session, "click", json!({ "target": role("button", "Pay") })).unwrap();
        assert_eq!(plugin.evaluate(session, "() => o.textContent"), "0", "{what} was still moving");
        plugin.close(session);
    }
}

#[test]
fn a_click_does_not_wait_for_a_change_of_color() {
    let mut plugin = Plugin::start();
    let session = plugin.open();
    let html = "<button style='transition: all 60s' onclick=\"o.textContent='paid'\">Pay</button><p id=o></p>";
    plugin.call(session, "goto", page(html)).unwrap();
    assert_eq!(plugin.evaluate(session, &change("backgroundColor", "red")), json!(["background-color"]));
    plugin.call(session, "click", json!({ "target": role("button", "Pay") })).unwrap();
    assert_eq!(plugin.evaluate(session, "() => o.textContent"), "paid");
}

#[test]
fn a_click_waits_for_what_a_neighbor_pushes_away() {
    click_while(
        "<div style='height: 0; transition: height 500ms linear'></div>",
        "const box = document.querySelector('div'); box.getBoundingClientRect(); box.style.height = '200px'; \
         box.ontransitionend = () => (isMoving = false)",
    );
}

#[test]
fn a_click_waits_for_what_the_last_click_moves_by_script() {
    click_after(
        "let start; const step = (now) => { \
           start ??= now; const part = Math.min((now - start) / 500, 1); \
           menu.style.marginLeft = part * 300 + 'px'; \
           if (part < 1) requestAnimationFrame(step); else isMoving = false; \
         }; requestAnimationFrame(step)",
    );
}

#[test]
fn a_click_waits_for_what_the_last_click_moves_by_style() {
    click_after(
        "menu.style.transition = 'margin-left 500ms linear'; menu.getBoundingClientRect(); menu.style.marginLeft = '300px'; \
         menu.ontransitionend = () => (isMoving = false)",
    );
}

#[test]
fn a_click_waits_for_what_a_neighbor_with_a_shadow_root_pushes_away() {
    click_while(
        "<div></div>",
        "const root = document.querySelector('div').attachShadow({ mode: 'open' }); \
         root.innerHTML = '<p style=\"margin: 0; height: 0\"></p>'; \
         for (let frame = 0; frame < 5; frame++) await new Promise(requestAnimationFrame); \
         const start = performance.now(); \
         const step = () => { \
           const part = Math.min((performance.now() - start) / 500, 1); \
           root.firstChild.style.height = part * 200 + 'px'; \
           if (part < 1) requestAnimationFrame(step); else isMoving = false; \
         }; \
         step()",
    );
}

#[test]
fn a_click_waits_for_what_a_script_moves() {
    click_while(
        "",
        "const start = performance.now(); \
         const step = () => { \
           const part = Math.min((performance.now() - start) / 500, 1); \
           button.style.marginLeft = part * 300 + 'px'; \
           if (part < 1) requestAnimationFrame(step); else isMoving = false; \
         }; \
         step()",
    );
}

#[test]
fn a_click_waits_for_what_a_script_moves_from_its_second_frame_on() {
    click_while(
        "",
        "for (let frame = 0; frame < 5; frame++) await new Promise(requestAnimationFrame); \
         let start; \
         const step = (now) => { \
           start ??= now; \
           const part = Math.min((now - start) / 500, 1); \
           button.style.marginLeft = part * 300 + 'px'; \
           if (part < 1) requestAnimationFrame(step); else isMoving = false; \
         }; \
         requestAnimationFrame(step)",
    );
}

/// Moves on in every picture, which come late as the process that draws them is stopped for a while.
#[cfg(unix)]
#[test]
fn a_click_waits_for_what_moves_in_a_page_that_is_slow_to_draw() {
    let mut plugin = Plugin::start();
    let session = plugin.open();
    plugin.call(session, "goto", page("<button onclick=\"o.textContent=isMoving\">Pay</button><p id=o>-</p>")).unwrap();
    let begin = "async () => { globalThis.isMoving = true; let moves = 0; const button = document.querySelector('button'); \
        const step = () => { button.style.marginLeft = ++moves * 5 + 'px'; \
          if (moves < 40) requestAnimationFrame(step); else isMoving = false; }; step(); }";
    let own = format!("everytest-chromium-{}-", plugin.process.id());
    let browser = processes_with(&own).into_iter().find(|line| !line.contains("--type=")).unwrap();
    let browser = browser.split(' ').next().unwrap();
    let listed = Command::new("ps").args(["-A", "-ww", "-o", "pid=,ppid=,args="]).output().unwrap().stdout;
    let listed = String::from_utf8_lossy(&listed).into_owned();
    let parents: std::collections::HashMap<_, _> =
        listed.lines().map(|line| line.split_whitespace()).filter_map(|mut ids| Some((ids.next()?, ids.next()?))).collect();
    // On Linux another process of the browser starts it.
    let is_ours = |pid: &&str| std::iter::successors(Some(*pid), |pid| parents.get(pid).copied()).any(|pid| pid == browser);
    let mut drawing =
        listed.lines().filter(|line| line.contains("--type=gpu-process")).filter_map(|line| line.split_whitespace().next());
    let drawing = drawing.find(is_ours).unwrap_or_else(|| panic!("nothing draws for {browser}:\n{listed}")).to_owned();
    let signal = move |name: &str| assert!(Command::new("kill").args([name, &drawing]).status().unwrap().success());
    plugin.call(session, "evaluate", json!({ "function": begin })).unwrap();
    signal("-STOP");
    let later = thread::spawn(move || {
        thread::sleep(Duration::from_millis(2500));
        signal("-CONT");
    });
    plugin.call(session, "click", json!({ "target": role("button", "Pay") })).unwrap();
    later.join().unwrap();
    assert_eq!(plugin.evaluate(session, "() => o.textContent"), "false", "the button was still moving");
}

#[test]
fn a_click_waits_for_a_frame_that_a_script_moves() {
    let mut plugin = Plugin::start();
    let session = plugin.open();
    let html = "<iframe srcdoc='<button onclick=\"parent.o.textContent=parent.isMoving\">Pay</button>'></iframe><p id=o>-</p>";
    plugin.call(session, "goto", page(html)).unwrap();
    let begin = "() => { globalThis.isMoving = true; const frame = document.querySelector('iframe'), start = performance.now(); \
        const step = () => { const part = Math.min((performance.now() - start) / 500, 1); \
          frame.style.marginLeft = part * 300 + 'px'; \
          if (part < 1) requestAnimationFrame(step); else isMoving = false; }; step(); }";
    plugin.call(session, "evaluate", json!({ "function": begin })).unwrap();
    let button =
        json!([{ "kind": "css", "value": "iframe" }, { "kind": "frame" }, { "kind": "role", "role": "button", "name": "Pay" }]);
    plugin.call(session, "click", json!({ "target": button })).unwrap();
    assert_eq!(plugin.evaluate(session, "() => o.textContent"), "false", "the frame was still moving");
}

#[test]
fn a_loaded_page_gets_the_scripts_that_it_asks_for_only_then() {
    let html = "<button>Pay</button><p id=o>-</p><script>onload = () => import('/late.js?' + Math.random())</script>";
    let script = "document.querySelector('button').onclick = () => o.textContent = 'heard'";
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            thread::spawn(move || {
                let mut request = String::new();
                BufReader::new(&stream).read_line(&mut request).unwrap();
                let is_script = request.contains("/late.js");
                if is_script {
                    thread::sleep(Duration::from_millis(100));
                }
                let (kind, body) = if is_script { ("text/javascript", script) } else { ("text/html", html) };
                let head = "HTTP/1.1 200 OK\r\nconnection: close";
                let _ = write!(stream, "{head}\r\ncontent-type: {kind}\r\ncontent-length: {}\r\n\r\n{body}", body.len());
            });
        }
    });
    let mut plugin = Plugin::start();
    let session = plugin.open();
    for _ in 0..10 {
        let began = Instant::now();
        plugin.call(session, "goto", json!({ "url": address })).unwrap();
        plugin.call(session, "click", json!({ "target": role("button", "Pay") })).unwrap();
        let took = began.elapsed();
        if plugin.evaluate(session, "() => o.textContent") == "heard" {
            return;
        }
        // A page that needs longer is taken as it is, which happens on a busy machine.
        assert!(took >= Duration::from_millis(200), "the page did not listen yet after {took:?}");
    }
    panic!("the page never listened");
}

/// What a page does once it has loaded goes on beside the test, until the test looks at the page.
#[test]
fn a_page_comes_to_life_beside_the_test() {
    let mut plugin = Plugin::start();
    let session = plugin.open();
    let html = "<button onclick=\"o.textContent = 'heard'\">Pay</button><p id=o>-</p><script>\
                const { port1, port2 } = new MessageChannel(); \
                port1.onmessage = () => { const end = performance.now() + 5; while (performance.now() < end); port2.postMessage(0) }; \
                onload = () => { at = performance.now(); port2.postMessage(0) }</script>";
    let mut shortest = Duration::MAX;
    for _ in 0..5 {
        let began = Instant::now();
        plugin.call(session, "goto", page(html)).unwrap();
        shortest = shortest.min(began.elapsed());
        let busy = plugin.evaluate(session, "() => performance.now() - at").as_f64().unwrap();
        assert!(busy >= 190.0, "looked at after {busy} ms");
        plugin.call(session, "click", json!({ "target": role("button", "Pay") })).unwrap();
        assert_eq!(plugin.evaluate(session, "() => o.textContent"), "heard");
    }
    assert!(shortest < Duration::from_millis(190), "it took {shortest:?} to load");
}

/// Opens a page that puts another menu in the place of the last `times` times, 120 ms apart, after it was loaded.
fn page_that_replaces(times: u32) -> Value {
    page(&format!(
        "<div id=row><p>Loading</p></div><p id=o>-</p><script>let count = 0; const build = () => {{ \
         const menu = document.createElement('div'); \
         menu.innerHTML = '<button>Open</button><input aria-label=Name>'; \
         menu.firstChild.onclick = () => menu.append(Object.assign(document.createElement('b'), {{ textContent: 'opened' }})); \
         row.replaceChildren(menu); o.textContent = count; if (count++ < {times}) setTimeout(build, 120); }}; \
         onload = () => setTimeout(build, 20)</script>"
    ))
}

#[test]
fn acts_on_what_a_page_that_starts_up_has_built_last() {
    let mut plugin = Plugin::start();
    let session = plugin.open();
    for _ in 0..3 {
        plugin.call(session, "goto", page_that_replaces(4)).unwrap();
        plugin.call(session, "click", json!({ "target": role("button", "Open") })).unwrap();
        plugin.call(session, "fill", json!({ "target": role("textbox", "Name"), "text": "Ada" })).unwrap();
        thread::sleep(Duration::from_millis(300));
        let left = "() => [o.textContent, document.querySelector('b')?.textContent, document.querySelector('input').value]";
        assert_eq!(plugin.evaluate(session, left), json!(["4", "opened", "Ada"]));
    }
}

#[test]
fn presses_on_a_canvas_once_it_is_drawn() {
    let mut plugin = Plugin::start();
    let session = plugin.open();
    let html = "<canvas id=c width=200 height=100></canvas><p id=o>-</p><script>let isDrawn = true; \
                c.onmousemove = () => { isDrawn = false; requestAnimationFrame(() => isDrawn = true) }; \
                c.onmousedown = () => o.textContent += isDrawn ? 'hit ' : 'missed '</script>";
    plugin.call(session, "goto", page(html)).unwrap();
    let canvas = json!([{ "kind": "css", "value": "canvas" }]);
    for x in [20, 60, 100] {
        let aim = json!({ "target": canvas, "position": { "x": x, "y": 50 }, "force": x == 60 });
        plugin.call(session, "click", aim).unwrap();
    }
    assert_eq!(plugin.evaluate(session, "() => o.textContent"), "-hit hit hit ");
}

/// Clicks a button in a menu that `begin` moves, right after the click that begins it.
fn click_after(begin: &str) {
    let mut plugin = Plugin::start();
    let session = plugin.open();
    let html = format!(
        "<button id=begin>Begin</button><div id=menu><button onclick=\"o.textContent=isMoving\">Pay</button></div><p id=o>-</p> \
         <script>begin.onclick = () => {{ globalThis.isMoving = true; {begin}; }}</script>"
    );
    plugin.call(session, "goto", page(&html)).unwrap();
    plugin.call(session, "click", json!({ "target": role("button", "Begin") })).unwrap();
    plugin.call(session, "click", json!({ "target": role("button", "Pay") })).unwrap();
    assert_eq!(plugin.evaluate(session, "() => o.textContent"), "false", "the menu was still moving");
}

/// Clicks a button below `html` while `begin` moves it, which sets `isMoving` to false when it is done.
fn click_while(html: &str, begin: &str) {
    let mut plugin = Plugin::start();
    let session = plugin.open();
    let html = format!("{html}<button onclick=\"o.textContent=isMoving\">Pay</button><p id=o>-</p>");
    plugin.call(session, "goto", page(&html)).unwrap();
    let begin =
        format!("async () => {{ globalThis.isMoving = true; const button = document.querySelector('button'); {begin}; }}");
    plugin.call(session, "evaluate", json!({ "function": begin })).unwrap();
    plugin.call(session, "click", json!({ "target": role("button", "Pay") })).unwrap();
    assert_eq!(plugin.evaluate(session, "() => o.textContent"), "false", "the button was still moving");
}

/// Changes a style of the button, and answers what is on its way to the new one.
fn change(style: &str, value: &str) -> String {
    format!(
        "() => {{ const button = document.querySelector('button'); getComputedStyle(button).{style}; \
         button.style.{style} = '{value}'; return button.getAnimations().map((a) => a.transitionProperty); }}"
    )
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

/// The processes with this text in their command line, as the system tells it: a number and the line.
fn processes_with(text: &str) -> Vec<String> {
    let mut command = if cfg!(windows) {
        let mut shell = Command::new("powershell");
        let list = "Get-CimInstance Win32_Process | ForEach-Object { '{0} {1}' -f $_.ProcessId, $_.CommandLine }";
        shell.args(["-NoProfile", "-Command", list]);
        shell
    } else {
        let mut list = Command::new("ps");
        list.args(["-A", "-ww", "-o", "pid=", "-o", "args="]);
        list
    };
    let said = command.output().unwrap();
    assert!(said.status.success());
    String::from_utf8_lossy(&said.stdout).lines().filter(|line| line.contains(text)).map(|line| line.trim().to_owned()).collect()
}

fn wait_for_end(own: &str) {
    let began = std::time::Instant::now();
    while !processes_with(own).is_empty() {
        assert!(began.elapsed().as_secs() < 30, "the browser goes on");
        thread::sleep(std::time::Duration::from_millis(100));
    }
}

#[test]
fn closes_the_browser_and_removes_its_profile() {
    let folder = std::env::temp_dir().join(format!("everytest profiles é Ж 日 {}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let place = folder.to_str().unwrap();
    let mut plugin = Plugin::start_in(&[("TMPDIR", place), ("TMP", place), ("TEMP", place)]);
    let own = format!("everytest-chromium-{}-", plugin.process.id());
    let session = plugin.open();
    plugin.call(session, "goto", page("<p>here</p>")).unwrap();
    assert!(!processes_with(&own).is_empty());
    // Chrome keeps files of its own beside the profile.
    let profiles = || {
        let names = std::fs::read_dir(&folder).unwrap().map(|entry| entry.unwrap().file_name().into_string().unwrap());
        names.filter(|name| name.starts_with(&own)).count()
    };
    assert_eq!(profiles(), 1);
    drop(plugin);
    wait_for_end(&own);
    assert_eq!(profiles(), 0);
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn no_browser_outlives_a_plugin_that_is_killed() {
    let mut plugin = Plugin::start();
    let own = format!("everytest-chromium-{}-", plugin.process.id());
    plugin.open();
    assert!(!processes_with(&own).is_empty());
    plugin.process.kill().unwrap();
    plugin.process.wait().unwrap();
    wait_for_end(&own);
}

#[test]
fn notices_the_end_of_one_browser_among_others() {
    const BROWSERS: u64 = 6;
    let mut plugin = Plugin::start();
    let own = format!("everytest-chromium-{}-", plugin.process.id());
    // All at once, so that a browser could get hold of what belongs to the next one.
    for number in 1..=BROWSERS {
        let params = json!({ "launch": { "number": number } });
        writeln!(plugin.input, "{}", json!({ "id": number, "method": "open", "params": params })).unwrap();
    }
    let mut sessions = Vec::new();
    while sessions.len() < BROWSERS as usize {
        let mut line = String::new();
        assert!(plugin.output.read_line(&mut line).unwrap() > 0, "the plugin stopped");
        let message: Value = serde_json::from_str(&line).unwrap();
        if message["id"].is_u64() {
            sessions.push(message["result"].as_u64().unwrap_or_else(|| panic!("{message}")));
        }
    }
    plugin.next = BROWSERS;
    let mut browsers = processes_with(&own);
    browsers.retain(|line| !line.contains("--type="));
    assert_eq!(browsers.len(), sessions.len(), "{browsers:?}");
    for left in (0..browsers.len()).rev() {
        let number = browsers[left].split_whitespace().next().unwrap();
        let (command, options): (_, &[&str]) = if cfg!(windows) { ("taskkill", &["/F", "/PID"]) } else { ("kill", &["-9"]) };
        assert!(Command::new(command).args(options).arg(number).output().unwrap().status.success());
        let mut alive = 0;
        for &session in &sessions {
            match plugin.call(session, "evaluate", json!({ "function": "() => 1" })) {
                Ok(_) => alive += 1,
                Err(error) => assert_eq!(error["code"], "closed", "{error}"),
            }
        }
        assert_eq!(alive, left);
    }
}

#[cfg(windows)]
#[test]
fn says_that_a_browser_is_too_old() {
    let program = std::env::var("ComSpec").unwrap();
    let mut plugin = Plugin::start_in(&[("EVERYTEST_CHROMIUM", &program)]);
    let error = plugin.request(json!({ "method": "open", "params": {} })).unwrap_err();
    let message = error["message"].as_str().unwrap();
    assert!(message.contains("only 117 and newer") && message.contains("npx playwright install"), "{message}");
}

#[cfg(unix)]
#[test]
fn says_why_a_browser_does_not_start() {
    use std::os::unix::fs::PermissionsExt;

    let browser = std::env::temp_dir().join(format!("everytest-no-browser-{}", std::process::id()));
    let script = "#!/bin/sh\necho 'error while loading shared libraries: libnspr4.so' >&2\nexit 127\n";
    std::fs::write(&browser, script).unwrap();
    std::fs::set_permissions(&browser, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut plugin = Plugin::start_in(&[("EVERYTEST_CHROMIUM", browser.to_str().unwrap())]);
    let error = plugin.request(json!({ "method": "open", "params": {} })).unwrap_err();
    std::fs::remove_file(&browser).unwrap();
    let message = error["message"].as_str().unwrap();
    assert!(message.contains("libnspr4.so"), "{message}");
    assert!(message.contains("npx playwright install-deps"), "{message}");
}

/// A whole browser takes far longer to open a page than the one that is only for tests, which had another name before.
#[cfg(unix)]
#[test]
fn prefers_the_browser_without_a_window() {
    use std::os::unix::fs::PermissionsExt;
    for name in ["chrome-headless-shell", "headless_shell"] {
        let builds = std::env::temp_dir().join(format!("everytest-builds-{}-{name}", std::process::id()));
        for (build, program) in [("chromium_headless_shell-1/chrome-linux", name), ("chromium-1/chrome-linux", "chrome")] {
            let folder = builds.join(build);
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(folder.join(program), "#!/bin/sh\necho \"this is $0\" >&2\nexit 1\n").unwrap();
            std::fs::set_permissions(folder.join(program), std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let mut plugin = Plugin::start_in(&[("PLAYWRIGHT_BROWSERS_PATH", builds.to_str().unwrap())]);
        let error = plugin.request(json!({ "method": "open", "params": {} })).unwrap_err();
        std::fs::remove_dir_all(&builds).unwrap();
        let message = error["message"].as_str().unwrap();
        assert!(message.contains(&format!("/{name}")), "{message}");
    }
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

/// Serves the same page for every path and counts what was asked for.
fn serve(html: &'static str) -> (String, std::sync::Arc<std::sync::atomic::AtomicUsize>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let asked = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let count = std::sync::Arc::clone(&asked);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut request = String::new();
            // Browsers also open connections that they then have no use for.
            if BufReader::new(&stream).read_line(&mut request).unwrap_or(0) == 0 {
                continue;
            }
            if request.contains("/script.js") {
                count.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            }
            let (kind, body) = if request.contains("/script.js") { ("text/javascript", "") } else { ("text/html", html) };
            let length = body.len();
            let head = "HTTP/1.1 200 OK\r\nconnection: close\r\ncache-control: max-age=3600";
            write!(stream, "{head}\r\ncontent-type: {kind}\r\ncontent-length: {length}\r\n\r\n{body}").ok();
        }
    });
    (address, asked)
}

const TRACES: &str = "async () => {
  await new Promise((done) => setTimeout(done, 150));
  const databases = (await indexedDB.databases()).length;
  const caches_ = (await caches.keys()).length;
  return [localStorage.length, sessionStorage.length, databases, caches_, document.cookie, window.name, history.length,
    document.querySelector('p:hover') !== null, innerWidth === 333].join()
}";

#[test]
fn shared_tabs_keep_no_trace_of_the_session_before() {
    // The page also stores something while it is being left, as scroll restoration does.
    let (address, asked) = serve(
        "<!doctype html><script src=/script.js></script><p style='position:fixed;inset:0;margin:0'>x</p>\
         <script>for (const e of ['pagehide', 'beforeunload', 'visibilitychange'])\
         addEventListener(e, () => { sessionStorage.late = localStorage.late = 1 })</script>",
    );
    let mut plugin = Plugin::start();
    let mut clean = Value::Null;
    for round in 1..=3 {
        let session = plugin.open_shared();
        plugin.call(session, "goto", json!({ "url": format!("{address}/one") })).unwrap();
        let traces = plugin.evaluate(session, TRACES);
        if round == 1 {
            clean = traces;
        } else {
            assert_eq!(traces, clean, "round {round}");
            assert_eq!(plugin.evaluate(session, "() => globalThis.mark ?? null"), Value::Null);
        }
        assert_eq!(asked.load(std::sync::atomic::Ordering::Relaxed), round, "the cache was shared");
        plugin.call(session, "goto", json!({ "url": format!("{address}/two") })).unwrap();
        plugin.call(session, "set_viewport", json!({ "width": 333, "height": 400 })).unwrap();
        plugin.call(session, "hover", json!({ "target": [{ "kind": "css", "value": "p" }] })).unwrap();
        let mess = "async () => {
          globalThis.mark = localStorage.a = sessionStorage.b = window.name = 'x';
          document.cookie = 'c=1; max-age=99';
          await caches.open('d');
          await new Promise((done) => (indexedDB.open('e').onsuccess = done));
          history.pushState({}, '', '/three');
        }";
        plugin.evaluate(session, mess);
        assert_ne!(plugin.evaluate(session, TRACES), clean);
        plugin.close(session);
    }
}

#[test]
fn shared_tabs_forget_every_site_they_visited() {
    let (one, _) = serve("<!doctype html><p>one</p>");
    let (two, _) = serve("<!doctype html><p>two</p>");
    let mut plugin = Plugin::start();
    let session = plugin.open_shared();
    for site in [&one, &two] {
        plugin.call(session, "goto", json!({ "url": site })).unwrap();
        plugin.evaluate(session, "() => { sessionStorage.a = localStorage.a = 1 }");
    }
    plugin.close(session);
    let session = plugin.open_shared();
    for site in [&one, &two] {
        plugin.call(session, "goto", json!({ "url": site })).unwrap();
        assert_eq!(plugin.evaluate(session, "() => sessionStorage.length + localStorage.length"), 0);
    }
}

#[test]
fn a_tab_that_left_a_window_open_is_not_shared() {
    let (address, _) = serve("<!doctype html><script>if (name) setInterval(() => (localStorage.late = 1), 5)</script>");
    let mut plugin = Plugin::start();
    let session = plugin.open_shared();
    plugin.call(session, "goto", json!({ "url": address })).unwrap();
    plugin.evaluate(
        session,
        "async () => { open('/', 'popup'); while (!localStorage.late) await new Promise((r) => setTimeout(r, 5)) }",
    );
    plugin.close(session);
    let session = plugin.open_shared();
    plugin.call(session, "goto", json!({ "url": address })).unwrap();
    let later = "async () => { await new Promise((done) => setTimeout(done, 100)); return localStorage.length }";
    assert_eq!(plugin.evaluate(session, later), 0);
}

#[test]
fn a_page_cannot_refuse_to_be_reset() {
    let (address, _) = serve("<!doctype html><script>onbeforeunload = (event) => event.preventDefault()</script>");
    let mut plugin = Plugin::start();
    // A browser that has just started may be slow for reasons of its own.
    let took = (0..4).map(|_| {
        let session = plugin.open_shared();
        plugin.call(session, "goto", json!({ "url": address })).unwrap();
        // Browsers only ask before leaving a page that somebody has used.
        plugin.call(session, "click", json!({ "target": [{ "kind": "css", "value": "html" }] })).unwrap();
        plugin.close(session);
        let started = std::time::Instant::now();
        let next = plugin.open_shared();
        let took = started.elapsed().as_millis();
        plugin.close(next);
        took
    });
    let took = took.min().unwrap();
    assert!(took < 1500, "the reset ran into its time limit: {took} ms");
}

#[test]
fn a_look_explains_why_nothing_matches() {
    let mut plugin = Plugin::start();
    let session = plugin.open();
    let html = "<title>Shop</title><h1>Checkout</h1><label>Password <input type=password value=secret></label>\
                <button id=save-order>Save order</button><button disabled>Pay now</button><button hidden>Remove</button>";
    plugin.call(session, "goto", page(html)).unwrap();

    let seen = plugin.call(session, "look", json!({ "target": role("button", "Save the order") })).unwrap();
    assert_eq!(seen["title"], "Shop");
    assert_eq!(seen["missing"], true);
    assert_eq!(seen["similar"], json!(["button \"Save order\""]));
    assert_eq!(
        seen["outline"],
        json!([
            "heading \"Checkout\"",
            "textbox \"Password\" [value \"•••\"]",
            "button \"Save order\"",
            "button \"Pay now\" [disabled]"
        ])
    );
    assert_eq!(seen["focus"], 2);

    let hidden = plugin.call(session, "look", json!({ "target": role("button", "Remove") })).unwrap();
    assert_eq!(hidden["similar"], json!(["button \"Remove\" [hidden]"]));
    for nothing_like_it in [role("button", "Log in"), json!([{ "kind": "label", "value": "City" }])] {
        let seen = plugin.call(session, "look", json!({ "target": nothing_like_it })).unwrap();
        assert_eq!((&seen["missing"], &seen["similar"]), (&json!(true), &json!([])));
    }
    let css = json!({ "target": [{ "kind": "css", "value": "#saveorder" }] });
    let css = plugin.call(session, "look", css).unwrap();
    assert!(css["similar"][0].as_str().unwrap().contains("save-order"), "{css}");
    let found = plugin.call(session, "look", json!({ "target": role("button", "Pay now") })).unwrap();
    assert_eq!((&found["missing"], &found["focus"]), (&json!(false), &json!(3)));
}

#[test]
fn a_password_is_in_no_name() {
    let mut plugin = Plugin::start();
    let session = plugin.open();
    let html = "<h1>Code <input type=password aria-label=Code value=secret></h1><h2>User <input aria-label=User value=ada></h2>";
    plugin.call(session, "goto", page(html)).unwrap();

    let seen = plugin.call(session, "look", json!({ "target": role("button", "Save") })).unwrap();
    let outline = seen["outline"].to_string();
    assert!(outline.contains("User ada") && !outline.contains("secret"), "{outline}");
}

#[test]
fn a_shared_tab_forgets_what_was_held() {
    let page_with = |script: &str| page(&format!("<body style='height:200px'><p id=o></p><script>{script}</script>"));
    let mut plugin = Plugin::start();
    let session = plugin.open_shared();
    plugin.call(session, "goto", page_with("")).unwrap();
    plugin.call(session, "mouse_move", json!({ "x": 50, "y": 50 })).unwrap();
    plugin.call(session, "mouse_down", json!({})).unwrap();
    plugin.call(session, "key_down", json!({ "key": "Shift" })).unwrap();
    plugin.close(session);

    let session = plugin.open_shared();
    plugin.call(session, "goto", page_with("onmousemove = (e) => (o.textContent = e.buttons + ' ' + e.shiftKey)")).unwrap();
    plugin.call(session, "mouse_move", json!({ "x": 20, "y": 20 })).unwrap();
    assert_eq!(plugin.evaluate(session, "() => o.textContent"), "0 false");
}

#[test]
fn a_shared_tab_forgets_what_was_watched_and_held() {
    let (address, _) = serve("<!doctype html><p>real</p>");
    let mut plugin = Plugin::start();
    let session = plugin.open_shared();
    plugin.call(session, "watch", json!({ "topic": "network" })).unwrap();
    plugin.call(session, "add_init_script", json!({ "source": "globalThis.left = 1" })).unwrap();
    plugin.call(session, "hold_requests", json!({ "patterns": ["*"] })).unwrap();
    plugin.close(session);

    let session = plugin.open_shared();
    // Nobody would answer for a request that is still held.
    plugin.call(session, "goto", json!({ "url": address })).unwrap();
    assert_eq!(plugin.evaluate(session, "() => typeof left"), "undefined");
}

/// Serves `pages` by their paths, on every address of this machine.
fn serve_pages(pages: &'static [(&str, &str)]) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let mut line = String::new();
            BufReader::new(&stream).read_line(&mut line).unwrap();
            let path = line.split(' ').nth(1).unwrap_or_default().to_owned();
            let body = pages
                .iter()
                .find(|(known, _)| *known == path)
                .map_or(String::new(), |(_, body)| body.replace("OTHER", &format!("http://other.localhost:{port}")));
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    port
}

const FORM: &str = "<p style='height: 900px'></p><label>Name <input></label> \
    <button onclick=\"document.querySelector('output').textContent = 'Hi ' + document.querySelector('input').value\">Greet</button><output></output>";

#[test]
fn works_inside_frames() {
    works_inside_frames_with("");
}

#[test]
fn works_inside_frames_of_other_processes() {
    works_inside_frames_with("--site-per-process");
}

fn works_inside_frames_with(flags: &str) {
    let port = serve_pages(&[
        ("/form", FORM),
        ("/same", "<p style='height: 900px'></p><iframe id=f style='border: 7px solid; padding: 5px' src=/form></iframe>"),
        ("/other", "<p style='height: 900px'></p><iframe id=f src=OTHER/form></iframe>"),
        ("/sandboxed", "<iframe id=f sandbox=allow-scripts src=/form></iframe>"),
        ("/nested", "<iframe id=outer src=OTHER/same></iframe>"),
    ]);
    let mut plugin = Plugin::start_with(flags);
    for (path, frames) in [("/same", &["#f"][..]), ("/other", &["#f"]), ("/sandboxed", &["#f"]), ("/nested", &["#outer", "#f"])] {
        let session = plugin.open();
        plugin.call(session, "goto", json!({ "url": format!("http://127.0.0.1:{port}{path}") })).unwrap();
        let inside = |part: Value| {
            let owners = frames.iter().flat_map(|owner| [json!({ "kind": "css", "value": owner }), json!({ "kind": "frame" })]);
            Value::from(owners.chain((!part.is_null()).then_some(part)).collect::<Vec<_>>())
        };
        let button = inside(json!({ "kind": "role", "role": "button", "name": "Greet" }));
        let output = inside(json!({ "kind": "css", "value": "output" }));

        plugin
            .call(session, "fill", json!({ "target": inside(json!({ "kind": "css", "value": "input" })), "text": "Ada" }))
            .unwrap_or_else(|error| panic!("{path}: {error}"));
        plugin.call(session, "click", json!({ "target": button })).unwrap_or_else(|error| panic!("{path}: {error}"));
        let greeted = json!({ "target": output, "matcher": "toHaveText", "expected": "Hi Ada" });
        plugin.call(session, "expect", greeted).unwrap_or_else(|error| panic!("{path}: {error}"));
        let title = json!({ "within": inside(Value::Null), "function": "() => document.querySelector('output').textContent" });
        assert_eq!(plugin.call(session, "evaluate", title).unwrap(), "Hi Ada", "{path}");
        plugin.close(session);
    }
}

#[test]
fn waits_for_frames_and_says_when_there_is_none() {
    let mut plugin = Plugin::start();
    let session = plugin.open();
    let script = "setTimeout(() => { const f = document.createElement('iframe'); f.srcdoc = '<b>late</b>'; document.body.append(f) }, 500)";
    plugin.call(session, "goto", page(&format!("<body><script>{script}</script>"))).unwrap();
    let inside = json!([{ "kind": "css", "value": "iframe" }, { "kind": "frame" }, { "kind": "css", "value": "b" }]);
    let check = |matcher: &str, not: bool| json!({ "target": inside, "matcher": matcher, "not": not, "timeout": 2000 });

    plugin.call(session, "expect", check("toBeVisible", true)).unwrap();
    plugin.call(session, "expect", check("toBeVisible", false)).unwrap();
    plugin.evaluate(session, "() => document.querySelector('iframe').remove()");
    plugin.call(session, "expect", check("toBeVisible", true)).unwrap();
    let error = plugin.call(session, "click", json!({ "target": inside, "timeout": 200 })).unwrap_err();
    assert_eq!(error["message"], "no frame matches");
}

#[test]
fn a_frame_that_was_just_replaced_is_there() {
    let mut plugin = Plugin::start();
    let session = plugin.open();
    let inside = json!([{ "kind": "css", "value": "iframe" }, { "kind": "frame" }, { "kind": "css", "value": "b" }]);
    let replace = "() => { const f = document.createElement('iframe'); document.querySelector('iframe').replaceWith(f); \
                   f.contentDocument.body.innerHTML = '<b>Shop</b>'; }";
    let is_hidden = json!({ "target": inside, "matcher": "toBeVisible", "not": true, "timeout": 300 });
    for (action, asked) in [("look", json!({ "target": inside, "timeout": 1000 })), ("expect", is_hidden)] {
        plugin.call(session, "goto", page("<title>Around it</title><iframe></iframe>")).unwrap();
        plugin.evaluate(session, replace);
        let answer = plugin.call(session, action, asked);
        match action {
            "look" => assert_eq!(answer.unwrap()["missing"], false),
            _ => assert!(answer.is_err(), "the text in the frame is visible"),
        }
    }
}

#[test]
fn only_a_password_in_a_frame_is_a_secret() {
    let mut plugin = Plugin::start();
    let session = plugin.open();
    let html = "<iframe srcdoc='<p contenteditable>text</p><input type=password>'></iframe>";
    plugin.call(session, "goto", page(html)).unwrap();
    for (place, is_secret) in [("p", false), ("input", true)] {
        let target = json!([{ "kind": "css", "value": "iframe" }, { "kind": "frame" }, { "kind": "css", "value": place }]);
        plugin.call(session, "click", json!({ "target": target })).unwrap();
        let typed = plugin.call(session, "types_secret", json!({})).unwrap();
        assert_eq!(typed["is_secret"], is_secret, "{place}: {typed}");
    }
}

#[test]
fn measures_what_a_click_opened_once_it_is_in_its_place() {
    let mut plugin = Plugin::start();
    let session = plugin.open();
    let script = "requestAnimationFrame(() => (menu.style.top = '300px'))";
    let html = format!(
        "<button onclick=\"{script}\">Open</button><p id=menu style='position: absolute; top: 100px; margin: 0'>Menu</p>"
    );
    for _ in 0..5 {
        plugin.call(session, "goto", page(&html)).unwrap();
        plugin.call(session, "click", json!({ "target": role("button", "Open") })).unwrap();
        let menu = json!([{ "kind": "css", "value": "#menu" }]);
        let place = plugin.call(session, "read", json!({ "target": menu, "property": "box" })).unwrap();
        assert_eq!(place["y"], 300.0, "{place}");
    }
}

/// A page may load what comes next in a second frame, and show that one instead of the first.
#[test]
fn looks_again_which_frame_matches() {
    let mut plugin = Plugin::start();
    let session = plugin.open();
    let script = "seen = []; setTimeout(() => { a.className = ''; b.className = 'shown' }, 700)";
    let frames = "<iframe id=a class=shown srcdoc='<p>old</p>'></iframe><iframe id=b \
                  srcdoc='<button onclick=\"parent.seen.push(1)\">New</button><input type=file>'></iframe>";
    let inside = |css: &str| json!([{ "kind": "css", "value": ".shown" }, { "kind": "frame" }, { "kind": "css", "value": css }]);
    let ways = [
        ("expect", json!({ "target": inside("button"), "matcher": "toHaveText", "expected": "New" })),
        ("click", json!({ "target": inside("button") })),
        ("dispatch_event", json!({ "target": inside("button"), "type": "click", "init": {} })),
        ("read", json!({ "target": inside("button"), "property": "text" })),
        ("set_files", json!({ "target": inside("input"), "paths": [] })),
    ];
    for (action, asked) in ways {
        plugin.call(session, "goto", page(&format!("{frames}<script>{script}</script>"))).unwrap();
        plugin.call(session, action, asked).unwrap_or_else(|error| panic!("{action}: {error}"));
        let clicks = usize::from(matches!(action, "click" | "dispatch_event"));
        assert_eq!(plugin.evaluate(session, "() => seen.length"), clicks, "{action}");
    }
}

/// An editor that keeps its own caret learns of a new one from `selectionchange`, which comes when the page draws.
#[test]
fn keys_wait_until_the_page_heard_where_the_caret_is() {
    let mut plugin = Plugin::start();
    let session = plugin.open();
    let script = "seen = []; for (const name of ['selectionchange', 'keydown']) \
                  document.addEventListener(name, (event) => seen.push(event.key ?? 'caret'))";
    let editor = json!([{ "kind": "css", "value": "div" }]);
    let ways = [
        ("click", json!({ "target": editor })),
        ("focus", json!({ "target": editor })),
        ("select_text", json!({ "target": editor })),
        ("evaluate", json!({ "function": "() => document.querySelector('div').focus()" })),
    ];
    for (action, params) in ways {
        plugin.call(session, "goto", page(&format!("<div contenteditable>one two</div><script>{script}</script>"))).unwrap();
        plugin.call(session, action, params).unwrap();
        plugin.call(session, "press", json!({ "target": editor, "key": "x" })).unwrap();
        let seen = plugin.evaluate(session, "() => seen");
        assert_eq!(seen[0], "caret", "{action}: {seen}");
    }
}

/// A dialog gives the focus to its first field in the frame after the click that opens it.
#[test]
fn the_focus_a_test_sets_comes_after_the_one_a_click_leads_to() {
    let mut plugin = Plugin::start();
    let session = plugin.open();
    let html = "<button onclick=\"requestAnimationFrame(() => second.focus())\">Open</button><input id=first><input id=second>\
                <script>seen = []; for (const box of [first, second]) box.onfocus = () => seen.push(box.id)</script>";
    for action in ["focus", "select_text"] {
        plugin.call(session, "goto", page(html)).unwrap();
        plugin.call(session, "click", json!({ "target": [{ "kind": "css", "value": "button" }] })).unwrap();
        plugin.call(session, action, json!({ "target": [{ "kind": "css", "value": "#first" }] })).unwrap();
        let seen = "() => new Promise((done) => requestAnimationFrame(() => setTimeout(() => done(seen))))";
        assert_eq!(plugin.evaluate(session, seen), json!(["second", "first"]), "{action}");
    }
}

/// Editors put the caret behind what was typed once they have drawn it, also when a key has moved it by then.
#[test]
fn a_key_that_moves_the_caret_waits_until_what_was_typed_is_drawn() {
    let mut plugin = Plugin::start();
    let session = plugin.open();
    let script = "const box = document.querySelector('div'); box.oninput = () => requestAnimationFrame(() => { \
                  getSelection().selectAllChildren(box); getSelection().collapseToEnd(); })";
    let editor = json!([{ "kind": "css", "value": "div" }]);
    let (x, home) = (json!({ "key": "x" }), json!({ "key": "Home" }));
    for (typing, text, moving) in [
        ("press", &x, "press"),
        ("press", &x, "key_down"),
        ("key_down", &x, "press"),
        ("insert_text", &json!({ "text": "x" }), "press"),
        ("fill", &json!({ "target": editor, "text": "x" }), "press"),
    ] {
        plugin.call(session, "goto", page(&format!("<div contenteditable>one</div><script>{script}</script>"))).unwrap();
        plugin.call(session, "focus", json!({ "target": editor })).unwrap();
        plugin.call(session, typing, text.clone()).unwrap();
        plugin.call(session, moving, home.clone()).unwrap();
        let caret =
            "() => new Promise((done) => requestAnimationFrame(() => setTimeout(() => done(getSelection().anchorOffset))))";
        assert_eq!(plugin.evaluate(session, caret), 0, "{typing}, then {moving}");
    }
}

/// The page is idle here, but the browser takes long to draw it. One frame alone may take longer than keys wait, on a busy machine.
#[test]
fn a_key_that_moves_the_caret_waits_for_slow_drawing() {
    let mut plugin = Plugin::start();
    let session = plugin.open();
    let html = "<style>i { position: fixed; inset: 0; z-index: -1; backdrop-filter: blur(30px) }</style><div contenteditable></div><script> \
        const box = document.querySelector('div'); \
        box.oninput = () => requestAnimationFrame(() => { getSelection().selectAllChildren(box); getSelection().collapseToEnd() }); \
        let turn = 0; \
        const spin = () => { document.body.style.background = `linear-gradient(${turn++}deg, red, blue)`; requestAnimationFrame(spin) }; \
        spin(); \
        const frames = async (count) => { \
            const began = performance.now(); \
            for (let i = 0; i < count; i++) await new Promise(requestAnimationFrame); \
            return (performance.now() - began) / count \
        }; \
        const slow = async () => { \
            for (let layers = 0; layers < 200; layers += 10) { \
                for (let i = 0; i < 10; i++) document.body.append(document.createElement('i')); \
                await frames(2); \
                if (await frames(4) > 250) return \
            } \
        }</script>";
    plugin.call(session, "goto", page(html)).unwrap();
    plugin.call(session, "evaluate", json!({ "function": "() => slow()", "timeout": 60000 })).unwrap();
    let mut early = 0;
    for _ in 0..5 {
        plugin.evaluate(session, "() => { box.textContent = 'one'; box.blur() }");
        plugin.call(session, "focus", json!({ "target": [{ "kind": "css", "value": "div" }] })).unwrap();
        plugin.call(session, "insert_text", json!({ "text": "x" })).unwrap();
        plugin.call(session, "press", json!({ "key": "Home" })).unwrap();
        let caret = plugin.evaluate(session, "async () => { await frames(2); return getSelection().anchorOffset }");
        early += usize::from(caret != 0);
    }
    assert!(early < 3, "{early} of 5 keys came too early");
}

/// Steps wait until the page is drawn, which would take them long if it never was.
#[test]
fn a_page_behind_another_is_drawn() {
    let mut plugin = Plugin::start();
    let session = plugin.open();
    plugin.call(session, "goto", page("<p>behind</p>")).unwrap();
    plugin.evaluate(session, "() => { open('about:blank') }");
    let drawn = "() => new Promise((done) => { requestAnimationFrame(() => done(true)); setTimeout(done, 5000, false); })";
    assert_eq!(plugin.evaluate(session, drawn), true);
}

#[test]
fn sessions_with_an_owner_share_no_clipboard_with_others() {
    const COPY: &str = "(text) => { document.body.innerHTML = `<textarea>${text}</textarea>`; \
        document.querySelector('textarea').select(); return document.execCommand('copy'); }";
    let mut plugin = Plugin::start();
    let mut open = |owner: &str| {
        let session = plugin.request(json!({ "method": "open", "params": { "owner": owner } })).unwrap().as_u64().unwrap();
        plugin.call(session, "goto", page("")).unwrap();
        session
    };
    let (a, b) = (open("a"), open("b"));
    for (session, text) in [(a, "of a"), (b, "of b")] {
        plugin.call(session, "evaluate", json!({ "function": format!("() => ({COPY})('{text}')") })).unwrap();
    }
    plugin
        .evaluate(a, "() => { document.body.innerHTML = '<textarea></textarea>'; document.querySelector('textarea').focus(); }");
    let chord = if cfg!(target_os = "macos") { "Meta+v" } else { "Control+v" };
    plugin.call(a, "press", json!({ "key": chord })).unwrap();
    assert_eq!(plugin.evaluate(a, "() => document.querySelector('textarea').value"), "of a");
}

/// Serves `html` at `/`, a stream that never ends at `/events` and, at `/last`, an answer that takes a while. Tells when
/// it gave that one. Chrome asks for an icon too, which does not count.
fn serve_slowly(html: &'static str) -> (String, Arc<Mutex<Option<Instant>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let last = Arc::new(Mutex::new(None));
    let answered = Arc::clone(&last);
    thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let answered = Arc::clone(&answered);
            thread::spawn(move || {
                let mut line = String::new();
                BufReader::new(&stream).read_line(&mut line).unwrap();
                let head = "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Type";
                match line.split(' ').nth(1).unwrap_or_default() {
                    "/" => write!(stream, "{head}: text/html\r\nContent-Length: {}\r\n\r\n{html}", html.len()).unwrap(),
                    "/events" => {
                        write!(stream, "{head}: text/event-stream\r\n\r\ndata: x\n\n").unwrap();
                        thread::sleep(Duration::from_mins(1));
                    }
                    "/last" => {
                        thread::sleep(Duration::from_millis(700));
                        *answered.lock().unwrap() = Some(Instant::now());
                        let _ = write!(stream, "{head}: text/html\r\nContent-Length: 1\r\n\r\nx");
                    }
                    _ => write!(stream, "HTTP/1.1 404 Not Found\r\nConnection: close\r\nContent-Length: 0\r\n\r\n").unwrap(),
                }
            });
        }
    });
    (address, last)
}

/// How long after its last answer a page counts as one with a quiet network.
fn quiet_after(html: &'static str) -> Duration {
    let (address, last) = serve_slowly(html);
    let mut plugin = Plugin::start();
    let session = plugin.request(json!({ "method": "open", "params": { "settings": { "followsRequests": true } } }));
    let session = session.unwrap().as_u64().unwrap();
    plugin.call(session, "goto", json!({ "url": address, "until": "commit" })).unwrap();
    plugin.call(session, "wait_for_load", json!({ "until": "networkidle" })).unwrap();
    last.lock().unwrap().expect("the network was not quiet yet").elapsed()
}

const QUIET: Duration = Duration::from_millis(500);

#[test]
fn the_network_is_quiet_half_a_second_after_the_last_request() {
    // The page is busy when that time is over, and still is when it counts as quiet.
    let after = quiet_after(
        "<script>fetch('/last').then((answer) => answer.text()).then(() => setTimeout(() => { \
           const end = performance.now() + 5000; while (performance.now() < end); }, 300))</script>",
    );
    assert!(after >= QUIET && after < Duration::from_millis(5300), "{after:?}");
}

#[test]
fn a_stream_of_events_does_not_keep_the_network_from_being_quiet() {
    let after = quiet_after("<script>new EventSource('/events'); fetch('/last')</script>");
    assert!(after >= QUIET, "{after:?}");
}

#[test]
fn the_network_is_quiet_once_that_of_every_frame_is() {
    let after = quiet_after("<iframe srcdoc=\"<script>setTimeout(() => fetch('/last'), 300)</script>\"></iframe>");
    assert!(after >= QUIET, "{after:?}");
}

#[test]
fn acts_after_what_the_page_does_when_it_is_drawn() {
    let file = std::env::temp_dir().join(format!("everytest-late-{}.txt", std::process::id()));
    std::fs::write(&file, "a").unwrap();
    let input = "<input id=target><input id=other>";
    let choice = "<select id=target><option>a</option><option>b</option><option>c</option></select>";
    let button = "<button id=target>Go</button>";
    let clicked = "target.onclick = () => (target.title += 'clicked')";
    let cases = [
        ("fill", input, "target.value = '365'", json!({ "text": "30" }), "target.value", json!("30")),
        ("fill", input, "target.value = '365'", json!({ "text": "" }), "target.value", json!("")),
        ("press", input, "other.focus()", json!({ "key": "a" }), "target.value + other.value.length", json!("a0")),
        ("focus", input, "other.focus()", json!({}), "document.activeElement.id", json!("target")),
        ("select_text", input, "target.value = '365'", json!({}), "target.selectionEnd - target.selectionStart", json!(3)),
        ("select", choice, "target.value = 'c'", json!({ "options": ["b"] }), "target.value", json!("b")),
        ("dispatch_event", button, clicked, json!({ "type": "click" }), "target.title", json!("clicked")),
        ("click", button, clicked, json!({}), "target.title", json!("clicked")),
        (
            "set_files",
            "<input id=target type=file>",
            "target.onchange = () => (target.title = target.files.length)",
            json!({ "paths": [file] }),
            "target.title",
            json!("1"),
        ),
    ];
    let mut plugin = Plugin::start();
    let session = plugin.open();
    let target = json!([{ "kind": "css", "value": "#target" }]);
    for (action, html, late, params, left, expected) in cases {
        // whether the test looked at the element first or the action waits for it
        for is_seen in [true, false] {
            plugin.call(session, "goto", page("")).unwrap();
            let show = format!("document.body.innerHTML = {html:?}; requestAnimationFrame(() => {{ {late} }})");
            // An idle page is drawn at once. Right after it was drawn, the next time is a while away.
            let after_drawing = format!("requestAnimationFrame(() => setTimeout(() => {{ {show} }}))");
            plugin.evaluate(session, &format!("() => {{ setTimeout(() => {after_drawing}, 100) }}"));
            if is_seen {
                plugin.call(session, "wait_for", json!({ "target": target, "state": "visible" })).unwrap();
            }
            let mut params = params.clone();
            params["target"] = target.clone();
            plugin.call(session, action, params).unwrap();
            let state = plugin.evaluate(session, &format!("() => new Promise((done) => setTimeout(() => done({left}), 100))"));
            assert_eq!(state, expected, "{action}, seen before: {is_seen}");
        }
    }
    std::fs::remove_file(file).unwrap();
}

#[test]
fn sessions_with_an_owner_are_prepared_ahead() {
    let mut plugin = Plugin::start();
    plugin.request(json!({ "method": "prepare", "params": { "sessions": 3, "at_once": 1 } })).unwrap();
    let mut open = || {
        let session = plugin.request(json!({ "method": "open", "params": { "owner": "a" } })).unwrap().as_u64().unwrap();
        let browser = plugin.call(session, "cdp_attach", json!({ "browser": true })).unwrap();
        let asked = json!({ "session": browser, "method": "Target.getBrowserContexts", "params": {} });
        let contexts = plugin.call(session, "cdp_send", asked).unwrap();
        (session, contexts["browserContextIds"].as_array().unwrap().len())
    };
    // The session's own, and one or two that wait.
    assert!(open().1 > 1);
    assert_eq!(open().1, 3);
    assert_eq!(open().1, 3);
}

#[test]
fn a_page_prepared_for_another_kind_of_session_keeps_nothing_of_it() {
    let mut plugin = Plugin::start();
    plugin.request(json!({ "method": "prepare", "params": { "sessions": 12, "at_once": 1 } })).unwrap();
    let mut see = |settings: Value| {
        let session = plugin.request(json!({ "method": "open", "params": { "settings": settings } })).unwrap().as_u64().unwrap();
        let look = "() => [screen.width, innerWidth, devicePixelRatio, navigator.userAgent, navigator.languages.join(), \
                    new Intl.NumberFormat().resolvedOptions().locale]";
        let seen = plugin.evaluate(session, look);
        plugin.close(session);
        seen
    };
    let phone = json!({
        "viewport": { "width": 390, "height": 700 }, "deviceScaleFactor": 3, "isMobile": true, "userAgent": "a phone", "locale": "fr-FR",
    });
    let desk = json!({ "viewport": { "width": 800, "height": 600 }, "locale": "de-DE" });
    let plain = see(json!({}));
    assert_ne!(plain[3], "a phone");
    let german = json!([800, 800, 1, plain[3], "de-DE", "de-DE"]);
    // A phone lays out a page that says nothing about it as if it were this wide.
    let french = json!([390, 980, 3, "a phone", "fr-FR", "fr-FR"]);
    // Two are ready at any time, so the third of a kind is the first that was prepared for it.
    for (settings, expected) in [(&phone, &french), (&json!({}), &plain), (&phone, &french), (&desk, &german)] {
        for _ in 0..3 {
            assert_eq!(see(settings.clone()), *expected);
        }
    }
}

/// A page can be much slower with it. The machine these tests run on has room for the browser's files.
/// The flags are what a test can see: a page that is only shown keeps nothing there, and how much slower it gets depends on
/// the machine.
#[cfg(target_os = "linux")]
#[test]
fn the_browser_does_without_dev_shm() {
    assert!(flags_of_the_browser(&json!({})).contains("--disable-dev-shm-usage"));
}

#[cfg(target_os = "linux")]
#[test]
fn a_test_can_have_the_browser_use_dev_shm() {
    let flags = flags_of_the_browser(&json!({ "ignored": ["--disable-dev-shm-usage"] }));
    assert!(!flags.contains("--disable-dev-shm-usage"), "{flags}");
}

/// Needs a disk of 3 GB that it may fill, at SMALL_DISK.
#[cfg(target_os = "linux")]
#[test]
#[ignore]
fn sessions_get_another_browser_when_the_room_for_its_files_runs_low() {
    let disk = std::env::var("SMALL_DISK").unwrap();
    let mut plugin = Plugin::start_in(&[("TMPDIR", &disk)]);
    let a = plugin.open();
    let first = browsers_of(&plugin);
    assert!(first.len() == 1 && first[0].contains("--disable-dev-shm-usage"), "{first:?}");

    let filler = format!("{disk}/filler");
    let listed = Command::new("df").args(["--output=avail", "-B1M", &disk]).output().unwrap();
    let free: u64 = String::from_utf8(listed.stdout).unwrap().lines().last().unwrap().trim().parse().unwrap();
    assert!(Command::new("fallocate").args(["-l", &format!("{}M", free - 300), &filler]).status().unwrap().success());

    let b = plugin.open();
    let both = browsers_of(&plugin);
    let with_flag = both.iter().filter(|flags| flags.contains("--disable-dev-shm-usage")).count();
    assert_eq!((both.len(), with_flag), (2, 1), "{both:?}");
    assert_eq!(plugin.evaluate(a, "() => 1 + 1"), 2);

    plugin.close(a);
    let last = browsers_of(&plugin);
    assert!(last.len() == 1 && !last[0].contains("--disable-dev-shm-usage"), "{last:?}");
    assert_eq!(plugin.evaluate(b, "() => 1 + 1"), 2);
    std::fs::remove_file(filler).unwrap();
}

/// Gives this computer an address and takes it away again, as a container does that starts and stops. Needs sudo.
#[cfg(target_os = "linux")]
#[test]
#[ignore]
fn a_page_that_still_connects_opens_when_the_network_changes() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    // SAFETY: the socket is open. With room for one that waits, the browser is the second and has to try again.
    assert_eq!(unsafe { libc::listen(listener.as_raw_fd(), 0) }, 0);
    let address = listener.local_addr().unwrap();
    let _first = TcpStream::connect(address).unwrap();
    let mut plugin = Plugin::start();
    let session = plugin.open();

    let changes = thread::spawn(move || {
        let connecting = format!(":{:04X} 02 ", address.port());
        while !std::fs::read_to_string("/proc/net/tcp").unwrap().contains(&connecting) {
            thread::sleep(Duration::from_millis(5));
        }
        for change in ["add", "del"] {
            let command = ["ip", "address", change, "127.0.0.9/32", "dev", "lo"];
            assert!(Command::new("sudo").args(command).status().unwrap().success());
            thread::sleep(Duration::from_millis(200));
        }
        thread::spawn(move || {
            for visitor in listener.incoming() {
                thread::spawn(move || {
                    let mut visitor = visitor.unwrap();
                    let _ = visitor.read(&mut [0; 4096]);
                    let _ = visitor.write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 4\r\nconnection: close\r\n\r\nopen");
                });
            }
        });
    });
    let opened = plugin.call(session, "goto", json!({ "url": format!("http://{address}/") }));
    // Also when the page did not open, or the address would stay.
    changes.join().unwrap();
    opened.unwrap();
}

#[cfg(target_os = "linux")]
fn flags_of_the_browser(launch: &Value) -> String {
    let mut plugin = Plugin::start();
    plugin.request(json!({ "method": "open", "params": { "launch": launch } })).unwrap();
    let flags = browsers_of(&plugin).concat();
    assert!(flags.contains("--remote-debugging-pipe"), "{flags}");
    flags
}

/// The flags of each browser that the plugin has started and not ended.
#[cfg(target_os = "linux")]
fn browsers_of(plugin: &Plugin) -> Vec<String> {
    let id = plugin.process.id().to_string();
    let listed = Command::new("ps").args(["-ww", "-o", "args=", "--ppid", &id]).output().unwrap();
    String::from_utf8(listed.stdout).unwrap().lines().map(ToOwned::to_owned).collect()
}
