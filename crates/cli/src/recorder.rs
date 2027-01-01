//! Does one step after another in a page that stays open, for Studio, where somebody records a test by using it.

use std::{
    path::{Path, PathBuf},
    process,
    time::Instant,
};

use everytest_engine::{Error, Filter, Options, Output, Result, session};
use everytest_protocol::{event::Event, studio::Steps};
use serde_json::json;
use tokio::io::{AsyncBufReadExt, BufReader, stdin};

use super::{mcp::Draft, text_environment};

/// Answers each line of stdin with the events of its steps, the last of which is [`Event::Finished`].
pub async fn serve(directory: PathBuf) -> Result<()> {
    let mut lines = BufReader::new(stdin()).lines();
    let mut pages = 0;
    while let Ok(Some(line)) = lines.next_line().await {
        let Ok(steps) = serde_json::from_str::<Steps>(&line) else { continue };
        // The engine goes on with what is open as long as the file is the same.
        pages += usize::from(steps.starts_over);
        let file = directory.join(format!(".everytest/recorder-{}-{pages}.ts", process::id()));
        let began = Instant::now();
        let outcome = act(&directory, file, &steps.code).await;
        tell(&Event::Finished {
            passed: matches!(outcome, Ok(true)),
            duration: began.elapsed().as_secs_f64() * 1000.0,
            problem: outcome.err().map(|error| error.to_string()),
        });
    }
    Ok(())
}

async fn act(directory: &Path, file: PathBuf, code: &str) -> Result<bool> {
    let options = Options {
        filters: vec![Filter { file: file.to_string_lossy().into_owned(), line: None }],
        overrides: json!({
            "quiet": false,
            "reporter": [["null"]],
            "use": { "actionTimeout": 5000, "screenshot": "off", "trace": "off", "video": "off" },
        }),
        keep_after: Some(0),
        live: Some(file.clone()),
        watch: true,
        env: text_environment(),
        ..Options::default()
    };
    let _file = Draft::write(
        file,
        &format!("import {{ test, expect }} from 'everytest';\ntest('recorded', async ({{ page }}) => {{\n{code}\n}});\n"),
    )?;
    let told = session::run(directory, &options, |output| {
        if let Output::Event(event) = output
            && !matches!(*event, Event::Finished { .. })
        {
            tell(&event);
        }
    });
    told.await?.unwrap_or_else(|| Err(Error::Setup("another run is going on in this folder; try again once it is over".into())))
}

fn tell(event: &Event) {
    println!("{}", json!(event));
}
