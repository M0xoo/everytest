//! `page.clock`: the time that pages think it is.

use std::{
    rc::Rc,
    time::{SystemTime, UNIX_EPOCH},
};

use everytest_language::Name;
use serde_json::{Value as Json, json};

use super::{
    World,
    browser::{Context, argument},
    date, frames,
    steps::record,
    value::{Flow, Host, Local, Stop, Value},
};

const CLOCK: &str = include_str!("clock.js");

/// The clock of all pages of a context.
pub struct Clock(pub Rc<Context>);

/// Milliseconds of a point in time, given as a date, a number or a text.
fn point(value: &Value) -> Flow<f64> {
    let time = match value {
        Value::Number(time) => *time,
        Value::Text(text) => date::parse(text),
        other => date::time_of(other).unwrap_or(f64::NAN),
    };
    if time.is_nan() { Err(Stop::error(format!("Invalid date: {}", value.to_text()))) } else { Ok(time) }
}

/// Milliseconds of a span, given as a number or as `ss`, `mm:ss` or `hh:mm:ss`.
fn span(value: &Value) -> Flow<f64> {
    let Some(text) = value.as_text() else { return Ok(value.to_number()) };
    let invalid = || Stop::error(format!("Clock only understands numbers, 'mm:ss' and 'hh:mm:ss', not '{text}'"));
    let parts = text.split(':').map(|part| part.parse::<u32>().ok().filter(|part| *part < 60 || !text.contains(':')));
    let parts = parts.collect::<Option<Vec<_>>>().filter(|parts| parts.len() <= 3).ok_or_else(invalid)?;
    Ok(parts.into_iter().fold(0.0, |all, part| all * 60.0 + f64::from(part)) * 1000.0)
}

impl Clock {
    async fn change(&self, world: &Rc<World>, method: &str, value: Json) -> Flow<()> {
        // It is about this very moment, which a later attempt does not have.
        world.cannot_repeat();
        let context = &self.0;
        let at = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64;
        let call = json!({ "kind": method, "value": value, "at": at });
        // New documents get there call by call, too.
        let source = format!("{CLOCK}\nglobalThis.__everytestClock.begin({call});");
        context.init_scripts.borrow_mut().push(source.clone());
        let code = Value::InPage(format!("(call) => {{ {CLOCK}\nreturn globalThis.__everytestClock.perform(call); }}").into());
        for page in context.open_pages() {
            page.tell_plugin(world, "add_init_script", json!({ "source": source })).await?;
            for frame in frames::all(&page) {
                frame.run(world, &code, Value::from_json(&call)).await?;
            }
        }
        Ok(())
    }
}

impl Host for Clock {
    fn kind(&self) -> &'static str {
        "clock"
    }

    fn call(self: Rc<Self>, world: Rc<World>, method: Name, arguments: Vec<Value>) -> Local<Flow<Value>> {
        Box::pin(async move {
            let first = argument(&arguments, 0);
            let value = match &*method {
                "install" => match first.field("time") {
                    Value::Undefined | Value::Null => Json::Null,
                    time => point(&time)?.into(),
                },
                "setFixedTime" | "setSystemTime" | "pauseAt" => point(&first)?.into(),
                "fastForward" | "runFor" => span(&first)?.into(),
                "resume" => Json::Null,
                _ => return Err(Stop::gap(format_args!("clock.{method}()"))),
            };
            let title = || format!("clock.{method}({})", if first.is_nothing() { String::new() } else { first.to_text() });
            record(&world, title, "call", async {
                let changed = self.change(&world, &method, value).await;
                changed.map_err(|stop| stop.reword(|message| format!("clock.{method}: {message}")))
            })
            .await?;
            Ok(Value::Undefined)
        })
    }
}

pub const METHODS: &[&str] = &["fastForward", "install", "pauseAt", "resume", "runFor", "setFixedTime", "setSystemTime"];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_spans() {
        let read = |text: &str| span(&text.into()).ok();
        assert_eq!(read("30"), Some(30_000.0));
        assert_eq!(read("30:00"), Some(1_800_000.0));
        assert_eq!(read("01:00:01"), Some(3_601_000.0));
        assert_eq!(read("1:99"), None);
        assert_eq!(read("soon"), None);
    }
}
