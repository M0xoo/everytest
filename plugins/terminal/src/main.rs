//! Runs programs in a terminal and tells what they show there.

mod film;
mod find;
mod keys;
mod parser;
mod picture;
mod pty;
mod screen;
mod terminal;

use std::{path::Path, process::Stdio, time::Duration};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use everytest_plugin_sdk::{
    Action, ActionKind, END_FILM, Events, FILM, Json, Pattern, Plugin, PluginError, Result, Setting, Setup, Usage, VIEW,
    from_json, phases, serve, settings, to_json,
};
use find::{Found, find};
use keys::MouseEvent;
use screen::Screen;
use serde_json::{Value, json};
use terminal::{Options, Outcome, Program, State, Terminal, command_line};
use tokio::io::AsyncWriteExt;

const ACTIONS: &[(ActionKind, &str, &str)] = &[
    (ActionKind::Act, "run", "Start a command line, or a list of a program and its arguments; { cwd, env, columns, rows }"),
    (ActionKind::Act, "exec", "Run a command without a terminal; { cwd, env, input }; answers { stdout, stderr, exitCode }"),
    (ActionKind::Act, "type", "Type a text"),
    (ActionKind::Act, "submit", "Type a text, if any, and press Enter"),
    (ActionKind::Act, "paste", "Paste a text"),
    (ActionKind::Act, "press", "Press a key such as `Enter`, `Control+c` or `Shift+Tab`"),
    (ActionKind::Act, "click", "Click in the middle of what was selected; { button: 'left' | 'middle' | 'right' }"),
    (ActionKind::Act, "hover", "Move the mouse to the middle of what was selected"),
    (ActionKind::Act, "wheel", "Turn the mouse wheel by some lines, down if positive"),
    (ActionKind::Act, "resize", "Change the size to { columns, rows }"),
    (ActionKind::Act, "kill", "Send a signal, SIGTERM by default"),
    (ActionKind::Act, "waitForExit", "Wait for the program to end; answers its exit code"),
    (ActionKind::Act, "screenshot", "A PNG of the screen, in base64; { path } to write it there"),
    (ActionKind::Read, "text", "The text on the screen, or of what was selected"),
    (ActionKind::Read, "output", "Everything printed so far, also what scrolled away"),
    (ActionKind::Read, "title", "The title the program gave its window"),
    (ActionKind::Read, "cursor", "Where the cursor is: { row, column, visible }"),
    (ActionKind::Read, "count", "How many times what was selected is on the screen"),
    (ActionKind::Read, "isVisible", "Whether it can be seen right now"),
    (ActionKind::Read, VIEW, "What there is to see"),
    (ActionKind::Act, FILM, "Film the screen"),
    (ActionKind::Act, END_FILM, "Stop filming, and write the video if there is a path for it"),
    (ActionKind::Select, "getByText", "Text on the screen, or a regular expression; { exact } minds the case"),
    (ActionKind::Select, "row", "One row of the screen, from 0, or from the end if negative"),
    (ActionKind::Select, "first", "The first of these"),
    (ActionKind::Select, "last", "The last of these"),
    (ActionKind::Select, "nth", "One of these, from 0"),
    (ActionKind::Expect, "toBeVisible", "It is on the screen"),
    (ActionKind::Expect, "toBeHidden", "It is not on the screen"),
    (ActionKind::Expect, "toHaveCount", "It is there this many times"),
    (ActionKind::Expect, "toHaveText", "Its text, or that of the screen, is this"),
    (ActionKind::Expect, "toContainText", "Its text, or everything printed so far, has this in it"),
    (
        ActionKind::Expect,
        "toHaveStyle",
        "All of it has { color, background, bold, dim, italic, underline, inverse, strikethrough }",
    ),
    (ActionKind::Expect, "toHaveTitle", "The window has this title"),
    (ActionKind::Expect, "toHaveExitCode", "The program ended with this code"),
];

struct Terminals;

impl Plugin for Terminals {
    type Session = Terminal;

    fn name(&self) -> &str {
        "terminal"
    }

    fn version(&self) -> &str {
        env!("CARGO_PKG_VERSION")
    }

    fn options(&self) -> Option<Vec<Setting>> {
        settings(&[
            ("columns", "How many characters fit into a line"),
            ("rows", "How many lines it has"),
            ("cwd", "The folder that programs start in"),
            ("env", "Added to the environment of the test, or removed from it when null"),
            ("timeout", "How long `run()` may take, in milliseconds"),
        ])
    }

    fn actions(&self) -> Vec<Action> {
        let action = |(kind, name, about): &(ActionKind, &str, &str)| Action {
            name: (*name).into(),
            description: (*about).into(),
            kind: *kind,
        };
        ACTIONS.iter().map(action).collect()
    }

    async fn open(&self, config: Option<&serde_json::value::RawValue>, _: Events) -> Result<Terminal> {
        Terminal::new(config.map(|config| from_json::<Setup>(Some(config))).transpose()?.unwrap_or_default())
    }

    async fn call(&self, terminal: &Terminal, action: &str, params: Option<&serde_json::value::RawValue>) -> Result<Json> {
        let usage: Usage = params.map(|params| from_json(Some(params))).transpose()?.unwrap_or_default();
        if action == VIEW {
            return to_json(&terminal.look());
        }
        to_json(&phases::spend(whole(action), answer(terminal, action, &usage)).await?)
    }

    async fn close(&self, terminal: &Terminal) -> Result<()> {
        terminal.close().await;
        Ok(())
    }
}

/// What the time of an action goes on if nothing more exact is known.
fn whole(action: &str) -> &'static str {
    match action {
        "exec" => phases::HANDLE,
        "run" => phases::START,
        "type" | "submit" | "paste" | "press" | "click" | "hover" | "wheel" => phases::INPUT,
        "screenshot" | FILM | END_FILM => phases::EVIDENCE,
        _ => phases::ENGINE,
    }
}

async fn answer(terminal: &Terminal, action: &str, usage: &Usage) -> Result<Value> {
    let limit = Duration::from_millis(usage.timeout);
    let (first, second) = (usage.args.first().unwrap_or(&Value::Null), usage.args.get(1));
    let text = || first.as_str().ok_or_else(|| PluginError::invalid("expected a text"));
    match action {
        "run" => {
            terminal.run(&command_line(first)?, shown_command(first)?, &Options::parse(second)?)?;
        }
        "exec" => return exec(terminal, first, second, limit).await,
        "type" => return Ok(json!(terminal.send_text(text()?, |_| Ok(keys::typed(text()?))).await?)),
        "submit" => {
            let text = if first.is_null() { "" } else { text()? };
            return Ok(json!(terminal.send_text(text, |_| Ok([keys::typed(text), b"\r".to_vec()].concat())).await?));
        }
        "paste" => return Ok(json!(terminal.send_text(text()?, |screen| Ok(keys::pasted(text()?, &screen.modes))).await?)),
        "press" => terminal.send(|screen| keys::press(text()?, &screen.modes)).await?,
        "click" | "hover" => {
            let place = terminal.until(limit, |state| only_one(state, usage)).await?;
            let button = match first["button"].as_str() {
                None | Some("left") => 0,
                Some("middle") => 1,
                Some("right") => 2,
                Some(other) => return Err(PluginError::invalid(format!("unknown button \"{other}\""))),
            };
            let events: &[MouseEvent] =
                if action == "hover" { &[MouseEvent::Move] } else { &[MouseEvent::Down(button), MouseEvent::Up(button)] };
            let all = |screen: &Screen| {
                events.iter().map(|event| keys::mouse(*event, place, &screen.modes)).collect::<Result<Vec<_>>>()
            };
            terminal.send(|screen| Ok(all(screen)?.concat())).await?;
        }
        "wheel" => {
            #[expect(clippy::cast_possible_truncation, reason = "nobody scrolls that far")]
            let lines = first.as_f64().ok_or_else(|| PluginError::invalid("expected a number of lines"))? as i64;
            let event = if lines < 0 { MouseEvent::WheelUp } else { MouseEvent::WheelDown };
            let turns = usize::try_from(lines.unsigned_abs()).unwrap_or(usize::MAX);
            let middle = |screen: &Screen| (screen.rows().len() / 2, screen.rows()[0].cells.len() / 2);
            terminal.send(|screen| Ok(keys::mouse(event, middle(screen), &screen.modes)?.repeat(turns))).await?;
        }
        "resize" => {
            let side = |name: &str| first[name].as_u64().and_then(|side| u16::try_from(side).ok());
            terminal.resize(side("columns"), side("rows"))?;
        }
        "kill" => terminal.signal(signal(first)?)?,
        "waitForExit" => {
            let ended = |state: &State| match state.program {
                Program::Ended(code) => Ok(Ok(code)),
                Program::Running => Ok(Err("the program is still running".to_owned())),
                Program::None => Err(PluginError::invalid("nothing ran in this terminal")),
            };
            return Ok(terminal.until(limit, ended).await?.into());
        }
        "screenshot" => {
            let picture = terminal.picture().await?;
            if let Some(path) = first["path"].as_str() {
                let path = terminal.directory().join(path);
                tokio::fs::create_dir_all(path.parent().unwrap_or(&path)).await.map_err(PluginError::internal)?;
                tokio::fs::write(&path, &picture).await.map_err(PluginError::internal)?;
            }
            return Ok(STANDARD.encode(picture).into());
        }
        FILM => terminal.film(),
        END_FILM => return Ok(json!(terminal.end_film(first.as_str().map(Path::new)).await?)),
        "text" if usage.target.is_empty() => return Ok(terminal.state().screen.lines().join("\n").into()),
        "text" => {
            let found = |state: &State| Ok(find(&state.screen, &usage.target)?.into_iter().next().ok_or_else(nothing));
            return Ok(terminal.until(limit, found).await?.text.into());
        }
        "output" => return Ok(terminal.state().screen.output().into()),
        "title" => return Ok(terminal.state().screen.title.clone().into()),
        "cursor" => {
            let screen = &terminal.state().screen;
            let (row, column) = screen.cursor();
            return Ok(json!({ "row": row, "column": column, "visible": screen.modes.cursor_visible }));
        }
        "count" => return Ok(find(&terminal.state().screen, &usage.target)?.len().into()),
        "isVisible" => return Ok((!find(&terminal.state().screen, &usage.target)?.is_empty()).into()),
        matcher => {
            let check = matcher_of(matcher, usage)?;
            terminal
                .until(limit, |state| {
                    let Seen { pass, expected, received } = check(state)?;
                    let not = if usage.not { "not " } else { "" };
                    Ok(if pass == usage.not { Err(format!("Expected: {not}{expected}\nReceived: {received}")) } else { Ok(()) })
                })
                .await?;
        }
    }
    Ok(Value::Null)
}

fn shown_command(line: &Value) -> Result<String> {
    Ok(if let Value::String(line) = line { line.clone() } else { command_line(line)?.join(" ") })
}

fn nothing() -> String {
    "nothing on the screen matches".to_owned()
}

fn only_one(state: &State, usage: &Usage) -> Result<Outcome<(usize, usize)>> {
    let found = find(&state.screen, &usage.target)?;
    if found.len() > 1 {
        let places: Vec<_> = found.iter().take(5).map(|found| format!("  {}", place(found))).collect();
        let hint = "choose with first(), last() or nth()";
        return Err(PluginError::invalid(format!("it is there {} times; {hint}:\n{}", found.len(), places.join("\n"))));
    }
    Ok(found.first().and_then(Found::middle).ok_or_else(nothing))
}

fn place(found: &Found) -> String {
    let (row, column) = found.start().unwrap_or_default();
    format!("{:?} at row {row}, column {column}", found.text)
}

fn signal(given: &Value) -> Result<i32> {
    Ok(match given.as_str() {
        None | Some("SIGTERM") => libc::SIGTERM,
        Some("SIGINT") => libc::SIGINT,
        Some("SIGHUP") => libc::SIGHUP,
        Some("SIGQUIT") => libc::SIGQUIT,
        Some("SIGKILL") => libc::SIGKILL,
        Some("SIGUSR1") => libc::SIGUSR1,
        Some("SIGUSR2") => libc::SIGUSR2,
        Some("SIGSTOP") => libc::SIGSTOP,
        Some("SIGCONT") => libc::SIGCONT,
        Some(other) => return Err(PluginError::invalid(format!("unknown signal \"{other}\""))),
    })
}

// --- expectations ---

struct Seen {
    pass: bool,
    expected: String,
    received: String,
}

type Check<'a> = Box<dyn Fn(&State) -> Result<Seen> + Send + Sync + 'a>;

fn matcher_of<'a>(matcher: &str, usage: &'a Usage) -> Result<Check<'a>> {
    let wanted = usage.args.first().unwrap_or(&Value::Null);
    let is_whole = usage.target.is_empty();
    let find = |state: &State| find(&state.screen, &usage.target);
    let shown =
        || wanted.get("regex").map_or_else(|| wanted.to_string(), |source| format!("/{}/", source.as_str().unwrap_or_default()));
    Ok(match matcher {
        "toBeVisible" | "toBeHidden" => {
            let is_wanted = matcher == "toBeVisible";
            Box::new(move |state| {
                let found = find(state)?;
                Ok(Seen {
                    pass: found.is_empty() != is_wanted,
                    expected: if is_wanted { "visible" } else { "hidden" }.to_owned(),
                    received: found.first().map_or_else(nothing, place),
                })
            })
        }
        "toHaveCount" => Box::new(move |state| {
            let count = find(state)?.len();
            Ok(Seen { pass: wanted.as_f64() == Some(count as f64), expected: shown(), received: count.to_string() })
        }),
        "toHaveText" | "toContainText" => {
            let pattern = Pattern::parse(wanted, true)?;
            let is_part = matcher == "toContainText";
            Box::new(move |state| {
                let received = match is_whole {
                    true if is_part => Some(state.screen.output()),
                    true => Some(state.screen.lines().join("\n")),
                    false => find(state)?.into_iter().next().map(|found| found.text),
                };
                let fits = |text: &String| if is_part { pattern.is_in(text) } else { pattern.is_all_of(text) };
                Ok(Seen {
                    pass: received.as_ref().is_some_and(fits),
                    expected: shown(),
                    received: received.map_or_else(nothing, |text| format!("{text:?}")),
                })
            })
        }
        "toHaveStyle" => {
            let wanted = wanted.as_object().ok_or_else(|| PluginError::invalid("expected a style"))?;
            Box::new(move |state| {
                let found = find(state)?;
                let Some(found) = found.first() else {
                    return Ok(Seen { pass: usage.not, expected: shown(), received: nothing() });
                };
                let mut other = None;
                for style in found.styles(&state.screen) {
                    let has = json!({
                        "color": style.color, "background": style.background, "bold": style.bold, "dim": style.dim,
                        "italic": style.italic, "underline": style.underline, "inverse": style.inverse,
                        "strikethrough": style.strikethrough, "blink": style.blink, "hidden": style.hidden,
                    });
                    if let Some(unknown) = wanted.keys().find(|name| has.get(name.as_str()).is_none()) {
                        return Err(PluginError::invalid(format!("unknown style \"{unknown}\"")));
                    }
                    if !wanted.iter().all(|(name, value)| is_style(&has[name], value)) {
                        let received = wanted.keys().map(|name| (name.clone(), named(&has[name]))).collect();
                        other = Some(Value::Object(received).to_string());
                        break;
                    }
                }
                Ok(Seen { pass: other.is_none(), expected: shown(), received: other.unwrap_or_else(&shown) })
            })
        }
        "toHaveTitle" => {
            let pattern = Pattern::parse(wanted, true)?;
            Box::new(move |state| {
                let title = &state.screen.title;
                Ok(Seen { pass: pattern.is_all_of(title), expected: shown(), received: format!("{title:?}") })
            })
        }
        "toHaveExitCode" => Box::new(move |state| {
            let (pass, received) = match state.program {
                Program::Ended(code) => (wanted.as_f64() == Some(code.into()), code.to_string()),
                Program::Running => (usage.not, "still running".to_owned()),
                Program::None => return Err(PluginError::invalid("nothing ran in this terminal")),
            };
            Ok(Seen { pass, expected: shown(), received })
        }),
        other => return Err(PluginError::unsupported(other)),
    })
}

const COLORS: [&str; 8] = ["black", "red", "green", "yellow", "blue", "magenta", "cyan", "white"];

/// Names for the first colours of the palette, and `#rrggbb` for exact ones.
fn named(value: &Value) -> Value {
    match value {
        Value::Null => "default".into(),
        Value::Array(parts) => {
            let parts: Vec<_> = parts.iter().map(|part| format!("{:02x}", part.as_u64().unwrap_or(0))).collect();
            format!("#{}", parts.concat()).into()
        }
        Value::Number(index) => match index.as_u64().and_then(|index| usize::try_from(index).ok()) {
            Some(index @ 0..8) => COLORS[index].into(),
            Some(index @ 8..16) => format!("bright {}", COLORS[index - 8]).into(),
            _ => value.clone(),
        },
        _ => value.clone(),
    }
}

fn is_style(has: &Value, wanted: &Value) -> bool {
    let is_name = |name: &Value| match (name, wanted) {
        (Value::String(name), Value::String(wanted)) => name.eq_ignore_ascii_case(wanted),
        _ => false,
    };
    wanted == has || has.as_f64().is_some_and(|has| wanted.as_f64() == Some(has)) || is_name(&named(has))
}

// --- without a terminal ---

async fn exec(terminal: &Terminal, given_line: &Value, given: Option<&Value>, limit: Duration) -> Result<Value> {
    let mut given = given.cloned().unwrap_or_default();
    let input = given.as_object_mut().and_then(|given| given.remove("input"));
    let line = command_line(given_line)?;
    let mut command = terminal.command(&line, &Options::parse(Some(&given))?);
    command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).process_group(0);
    let mut child = command.spawn().map_err(|error| PluginError::invalid(format!("cannot run {}: {error}", line[0])))?;
    let group = child.id().unwrap_or_default();
    let stdin = child.stdin.take();
    let feed = async {
        if let (Some(mut stdin), Some(input)) = (stdin, input.as_ref().and_then(Value::as_str)) {
            // It may well end without reading everything.
            let _ = stdin.write_all(input.as_bytes()).await;
        }
    };
    let work = async { tokio::join!(child.wait_with_output(), feed).0 };
    let Ok(output) = tokio::time::timeout(limit, work).await else {
        pty::signal(group, libc::SIGKILL);
        return Err(PluginError::timeout("it is still running"));
    };
    let output = output.map_err(PluginError::internal)?;
    let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
    let (stdout, stderr, code) = (text(&output.stdout), text(&output.stderr), pty::code(output.status));
    *terminal.last_exec.lock().unwrap() = Some((shown_command(given_line)?, code, format!("{stdout}{stderr}")));
    Ok(json!({ "stdout": stdout, "stderr": stderr, "exitCode": code }))
}

#[tokio::main]
async fn main() -> std::io::Result<()> {
    serve(Terminals).await
}
