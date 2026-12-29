//! The todos of bench/suites/api/server.mjs, with a thread for every connection: how much do more workers bring when the
//! server is not what they wait for? It writes the same log, and needs nothing but `rustc -O`.
use std::collections::BTreeMap;
use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};

type Todos = Arc<Mutex<(u64, BTreeMap<u64, (String, bool)>)>>;

fn todo(id: u64, (title, done): &(String, bool)) -> String {
    format!(r#"{{"id":{id},"title":"{title}","done":{done}}}"#)
}

/// The titles of the tests hold nothing that JSON escapes.
fn title(text: &str) -> Option<String> {
    let rest = text.split_once("\"title\"")?.1.split_once('"')?.1;
    Some(rest.split_once('"')?.0.to_owned())
}

fn done(text: &str) -> Option<bool> {
    Some(text.split_once("\"done\"")?.1.trim_start_matches([':', ' ']).starts_with("true"))
}

fn answer(method: &str, target: &str, is_known: bool, text: &str, todos: &Todos) -> (u16, String) {
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    if path == "/health" {
        return (200, r#"{"ok":true}"#.into());
    }
    if !is_known {
        return (401, r#"{"error":"who are you?"}"#.into());
    }
    let id: u64 = path.split('/').nth(2).and_then(|id| id.parse().ok()).unwrap_or(0);
    let mut held = todos.lock().unwrap();
    let (next, all) = &mut *held;
    if method == "GET" && id == 0 {
        let wanted = query.strip_prefix("done=").map(|done| done == "true");
        let shown: Vec<_> = all.iter().filter(|(_, (_, done))| wanted.is_none_or(|wanted| wanted == *done)).map(|(id, one)| todo(*id, one)).collect();
        return (200, format!("[{}]", shown.join(",")));
    }
    if method == "POST" {
        let Some(title) = title(text).filter(|title| !title.is_empty()) else { return (422, r#"{"error":"title is missing"}"#.into()) };
        *next += 1;
        let one = (title, false);
        let said = todo(*next, &one);
        all.insert(*next, one);
        return (201, said);
    }
    if method == "DELETE" && all.remove(&id).is_some() {
        return (204, String::new());
    }
    let Some(one) = all.get_mut(&id) else { return (404, r#"{"error":"no such todo"}"#.into()) };
    if method == "PATCH" {
        one.0 = title(text).unwrap_or(one.0.clone());
        one.1 = done(text).unwrap_or(one.1);
    }
    (200, todo(id, one))
}

fn serve(stream: TcpStream, todos: &Todos, log: &File) -> std::io::Result<()> {
    stream.set_nodelay(true)?;
    let mut writer = stream.try_clone()?;
    let mut reader = BufReader::new(stream);
    loop {
        let mut first = String::new();
        if reader.read_line(&mut first)? == 0 {
            return Ok(());
        }
        let mut words = first.split_whitespace();
        let (method, target) = (words.next().unwrap_or(""), words.next().unwrap_or("/"));
        let (mut length, mut is_known, mut is_last) = (0, false, false);
        loop {
            let mut line = String::new();
            reader.read_line(&mut line)?;
            let Some((name, value)) = line.trim_end().split_once(':') else { break };
            match (name.to_ascii_lowercase().as_str(), value.trim()) {
                ("content-length", value) => length = value.parse().unwrap_or(0),
                ("authorization", value) => is_known = value == "Bearer test-token",
                ("connection", value) => is_last = value.eq_ignore_ascii_case("close"),
                _ => {}
            }
        }
        let mut body = vec![0; length];
        reader.read_exact(&mut body)?;
        let text = String::from_utf8_lossy(&body);
        if target == "/forget" {
            todos.lock().unwrap().1.clear();
            write!(writer, "HTTP/1.1 204 No Content\r\n\r\n")?;
            continue;
        }
        let (status, said) = answer(method, target, is_known, &text, todos);
        let place: String = target.split('/').map(|part| if part.parse::<u64>().is_ok() { "*" } else { part }).collect::<Vec<_>>().join("/");
        let asked: String = text.chars().filter(|sign| !sign.is_whitespace()).collect();
        let mut log = log;
        log.write_all(format!("{method} {place} {asked} {status}\n").as_bytes())?;
        let length = if status == 204 { String::new() } else { format!("content-length: {}\r\n", said.len()) };
        writer.write_all(format!("HTTP/1.1 {status} Said\r\ncontent-type: application/json\r\n{length}\r\n{said}").as_bytes())?;
        if is_last {
            return Ok(());
        }
    }
}

fn main() {
    let log = Arc::new(OpenOptions::new().append(true).create(true).open(std::env::args().nth(1).unwrap()).unwrap());
    let todos = Todos::default();
    for stream in TcpListener::bind("127.0.0.1:4311").unwrap().incoming().flatten() {
        let (todos, log) = (Arc::clone(&todos), Arc::clone(&log));
        std::thread::spawn(move || serve(stream, &todos, &log));
    }
}
