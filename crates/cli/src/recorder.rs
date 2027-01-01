//! Does one step after another in a page or terminal that stays open, for Studio, where somebody records a test by using it.

use std::{
    cell::{Cell, RefCell},
    path::{Path, PathBuf},
    process,
    time::{Duration, Instant},
};

use everytest_engine::{Error, Filter, Options, Output, Result, session};
use everytest_protocol::{event::Event, studio::Steps};
use serde_json::{Value, json};
use tokio::{
    io::{AsyncBufReadExt, BufReader, stdin},
    time::timeout,
};

use super::{mcp::Draft, text_environment};

/// How soon the screen of a terminal is looked at again, and how rarely if nothing happens there.
const SOON: Duration = Duration::from_millis(100);
const RARELY: Duration = Duration::from_secs(2);

/// Answers each line of stdin with the events of its steps, the last of which is [`Event::Finished`]. A program prints when it
/// likes, so between them it tells how the screen of a terminal looks.
pub async fn serve(directory: PathBuf) -> Result<()> {
    let mut lines = BufReader::new(stdin()).lines();
    let (mut pages, mut file) = (0, PathBuf::new());
    let mut rest = None;
    let shown = RefCell::new(None);
    loop {
        let line = match rest {
            Some(rest) => timeout(rest, lines.next_line()).await,
            None => Ok(lines.next_line().await),
        };
        let Ok(line) = line else {
            let has_changed = look(&directory, &file, &shown).await;
            rest = rest.map(|rest| if has_changed { SOON } else { (rest * 3 / 2).min(RARELY) });
            continue;
        };
        let Ok(Some(line)) = line else { return Ok(()) };
        let Ok(steps) = serde_json::from_str::<Steps>(&line) else { continue };
        // The engine goes on with what is open as long as the file is the same.
        pages += usize::from(steps.starts_over);
        file = directory.join(format!(".everytest/recorder-{}-{pages}.ts", process::id()));
        let began = Instant::now();
        let outcome = act(&directory, &file, &steps, |event| {
            if let Event::Screen { shows, .. } = event {
                shown.replace(Some(json!(shows)));
            }
            tell(event);
        });
        let outcome = outcome.await;
        tell(&Event::Finished {
            passed: matches!(outcome, Ok(true)),
            duration: began.elapsed().as_secs_f64() * 1000.0,
            problem: outcome.err().map(|error| error.to_string()),
        });
        rest = steps.in_terminal.then_some(SOON);
    }
}

/// Tells how the screen of the terminal looks, if it is not as it was `shown` last.
async fn look(directory: &Path, file: &Path, shown: &RefCell<Option<Value>>) -> bool {
    let has_changed = Cell::new(false);
    let steps = Steps { code: "await terminal.text();".into(), starts_over: false, in_terminal: true };
    let looked = act(directory, file, &steps, |event| {
        if let Event::Screen { shows, .. } = event {
            let shows = Some(json!(shows));
            if *shown.borrow() != shows {
                shown.replace(shows);
                has_changed.set(true);
                tell(event);
            }
        }
    });
    // Another run may be going on. There is a next time.
    let _ = looked.await;
    has_changed.get()
}

async fn act(directory: &Path, file: &Path, steps: &Steps, hear: impl Fn(&Event)) -> Result<bool> {
    let options = Options {
        filters: vec![Filter { file: file.to_string_lossy().into_owned(), line: None }],
        overrides: json!({
            "quiet": false,
            "reporter": [["null"]],
            "use": { "actionTimeout": 5000, "screenshot": "off", "trace": "off", "video": "off" },
        }),
        keep_after: Some(0),
        live: Some(file.to_owned()),
        watch: true,
        env: text_environment(),
        ..Options::default()
    };
    let (fixture, code) = (if steps.in_terminal { "terminal" } else { "page" }, &steps.code);
    let _file = Draft::write(
        file.to_owned(),
        &format!("import {{ test, expect }} from 'everytest';\ntest('recorded', async ({{ {fixture} }}) => {{\n{code}\n}});\n"),
    )?;
    let told = session::run(directory, &options, |output| {
        if let Output::Event(event) = output
            && !matches!(*event, Event::Finished { .. })
        {
            hear(&event);
        }
    });
    told.await?.unwrap_or_else(|| Err(Error::Setup("another run is going on in this folder; try again once it is over".into())))
}

fn tell(event: &Event) {
    println!("{}", json!(event));
}
