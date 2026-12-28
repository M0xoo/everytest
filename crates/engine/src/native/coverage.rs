//! `page.coverage`: which scripts and styles a page used.

use std::{
    cell::RefCell,
    collections::{BTreeMap, HashMap},
    rc::Rc,
};

use everytest_language::Name;
use serde_json::{Value as Json, json};

use super::{
    World,
    browser::{Page, argument},
    cdp::CdpSession,
    value::{Flow, Host, Local, Stop, Value},
};

/// Scripts or style sheets of the page by their id: the address, and the text once that is known.
type Known = Rc<RefCell<HashMap<String, (String, Option<String>)>>>;

#[derive(Default)]
pub struct Recording {
    script: RefCell<Option<(Rc<CdpSession>, Known, bool)>>,
    style: RefCell<Option<(Rc<CdpSession>, Known)>>,
}

pub struct Coverage(pub Rc<Page>);

/// What tells the two kinds apart.
struct Kind {
    /// The event about a new one, and the names of its id.
    added: &'static str,
    id: &'static str,
    read: &'static str,
    text: &'static str,
}

const SCRIPT: Kind =
    Kind { added: "Debugger.scriptParsed", id: "scriptId", read: "Debugger.getScriptSource", text: "scriptSource" };
const STYLE: Kind = Kind { added: "CSS.styleSheetAdded", id: "styleSheetId", read: "CSS.getStyleSheetText", text: "text" };

async fn read(session: &CdpSession, world: &Rc<World>, kind: &Kind, id: &str) -> Option<String> {
    // Whatever left with its document cannot be read any more.
    let answer = session.ask_quietly(world, kind.read, json!({ kind.id: id })).await.ok()?;
    answer[kind.text].as_str().map(str::to_owned)
}

/// Notes what the page loads, with its text while that can be had.
fn watch(session: &Rc<CdpSession>, world: &Rc<World>, kind: &'static Kind, with_unnamed: bool, starts_over: bool) -> Known {
    let known = Known::default();
    let (noted, reader) = (Rc::clone(&known), Rc::downgrade(session));
    let note = Value::native("note", move |world, arguments| {
        let (known, session) = (Rc::clone(&noted), reader.upgrade());
        async move {
            let told = argument(&arguments, 0);
            let told = if kind.id == STYLE.id { told.field("header") } else { told };
            let (id, url) = (told.field(kind.id).to_text(), told.field(if kind.id == STYLE.id { "sourceURL" } else { "url" }));
            let url = url.as_text().map(ToString::to_string).unwrap_or_default();
            if let Some(session) = session.filter(|_| with_unnamed || !url.is_empty()) {
                known.borrow_mut().insert(id.clone(), (url.clone(), None));
                let text = read(&session, &world, kind, &id).await;
                if let Some(entry) = known.borrow_mut().get_mut(&id) {
                    entry.1 = text;
                }
            }
            Ok(Value::Undefined)
        }
    });
    session.tell(world, kind.added, note);
    if starts_over {
        let known = Rc::clone(&known);
        let forget = move |_: &[Value]| {
            known.borrow_mut().clear();
            Ok(Value::Undefined)
        };
        session.tell(world, "Runtime.executionContextsCleared", Value::pure("forget", forget));
    }
    known
}

/// The parts that are used, without overlaps.
fn merged(mut ranges: Vec<(u64, u64)>) -> Vec<Json> {
    ranges.sort_unstable();
    let mut all: Vec<(u64, u64)> = Vec::new();
    for (start, end) in ranges {
        match all.last_mut() {
            Some(last) if start <= last.1 => last.1 = last.1.max(end),
            _ => all.push((start, end)),
        }
    }
    all.into_iter().map(|(start, end)| json!({ "start": start, "end": end })).collect()
}

impl Coverage {
    async fn start_scripts(&self, world: &Rc<World>, given: &Value) -> Flow<()> {
        if self.0.recording.script.borrow().is_some() {
            return Err(Stop::error("coverage.startJSCoverage: JSCoverage is already enabled"));
        }
        let session = CdpSession::open(&self.0, world, false).await?;
        let with_unnamed = given.field("reportAnonymousScripts").is_true();
        let starts_over = !matches!(given.field("resetOnNavigation"), Value::Bool(false));
        let known = watch(&session, world, &SCRIPT, with_unnamed, starts_over);
        for (command, params) in [
            ("Runtime.enable", json!({})),
            ("Profiler.enable", json!({})),
            ("Profiler.startPreciseCoverage", json!({ "callCount": true, "detailed": true })),
            ("Debugger.enable", json!({})),
            ("Debugger.setSkipAllPauses", json!({ "skip": true })),
        ] {
            session.ask_quietly(world, command, params).await?;
        }
        *self.0.recording.script.borrow_mut() = Some((session, known, with_unnamed));
        Ok(())
    }

    async fn stop_scripts(&self, world: &Rc<World>) -> Flow<Json> {
        let Some((session, known, with_unnamed)) = self.0.recording.script.take() else {
            return Err(Stop::error("coverage.stopJSCoverage: JSCoverage is not enabled"));
        };
        let taken = session.ask_quietly(world, "Profiler.takePreciseCoverage", json!({})).await?;
        let mut entries = Vec::new();
        for script in taken["result"].as_array().into_iter().flatten() {
            let id = script["scriptId"].as_str().unwrap_or_default();
            let Some((url, text)) = known.borrow().get(id).cloned() else { continue };
            if url.is_empty() && !with_unnamed {
                continue;
            }
            let text = match text {
                Some(text) => Some(text),
                None => read(&session, world, &SCRIPT, id).await,
            };
            let mut entry = script.clone();
            entry["source"] = text.into();
            entries.push(entry);
        }
        for command in ["Profiler.stopPreciseCoverage", "Profiler.disable", "Debugger.disable"] {
            session.ask_quietly(world, command, json!({})).await?;
        }
        session.end(world).await?;
        Ok(entries.into())
    }

    async fn start_styles(&self, world: &Rc<World>, given: &Value) -> Flow<()> {
        if self.0.recording.style.borrow().is_some() {
            return Err(Stop::error("coverage.startCSSCoverage: CSSCoverage is already enabled"));
        }
        let session = CdpSession::open(&self.0, world, false).await?;
        let starts_over = !matches!(given.field("resetOnNavigation"), Value::Bool(false));
        let known = watch(&session, world, &STYLE, false, starts_over);
        for command in ["Runtime.enable", "DOM.enable", "CSS.enable", "CSS.startRuleUsageTracking"] {
            session.ask_quietly(world, command, json!({})).await?;
        }
        *self.0.recording.style.borrow_mut() = Some((session, known));
        Ok(())
    }

    async fn stop_styles(&self, world: &Rc<World>) -> Flow<Json> {
        let Some((session, known)) = self.0.recording.style.take() else {
            return Err(Stop::error("coverage.stopCSSCoverage: CSSCoverage is not enabled"));
        };
        let taken = session.ask_quietly(world, "CSS.stopRuleUsageTracking", json!({})).await?;
        let mut used: BTreeMap<String, Vec<(u64, u64)>> = BTreeMap::new();
        for rule in taken["ruleUsage"].as_array().into_iter().flatten().filter(|rule| rule["used"] == true) {
            let place = |name: &str| rule[name].as_f64().unwrap_or_default() as u64;
            let sheet = rule["styleSheetId"].as_str().unwrap_or_default().to_owned();
            used.entry(sheet).or_default().push((place("startOffset"), place("endOffset")));
        }
        let sheets: BTreeMap<_, _> = known.borrow().clone().into_iter().collect();
        let mut entries = Vec::new();
        for (id, (url, text)) in sheets {
            let text = match text {
                Some(text) => text,
                None => read(&session, world, &STYLE, &id).await.unwrap_or_default(),
            };
            entries.push(json!({ "url": url, "ranges": merged(used.remove(&id).unwrap_or_default()), "text": text }));
        }
        for command in ["CSS.disable", "DOM.disable"] {
            session.ask_quietly(world, command, json!({})).await?;
        }
        session.end(world).await?;
        Ok(entries.into())
    }
}

impl Host for Coverage {
    fn kind(&self) -> &'static str {
        "coverage"
    }

    fn call(self: Rc<Self>, world: Rc<World>, method: Name, arguments: Vec<Value>) -> Local<Flow<Value>> {
        Box::pin(async move {
            let given = argument(&arguments, 0);
            match &*method {
                "startJSCoverage" => self.start_scripts(&world, &given).await?,
                "startCSSCoverage" => self.start_styles(&world, &given).await?,
                "stopJSCoverage" => return Ok(Value::from_json(&self.stop_scripts(&world).await?)),
                "stopCSSCoverage" => return Ok(Value::from_json(&self.stop_styles(&world).await?)),
                _ => return Err(Stop::gap(format_args!("coverage.{method}()"))),
            }
            Ok(Value::Undefined)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn joins_parts_that_touch() {
        let all = Json::from(merged(vec![(8, 9), (0, 4), (2, 6), (6, 7)]));
        assert_eq!(all, json!([{ "start": 0, "end": 7 }, { "start": 8, "end": 9 }]));
    }
}
