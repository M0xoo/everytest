//! `ariaSnapshot`: what a page shows, for tests and agents to read, with what the frames in it show.

use std::{cell::RefCell, pin::Pin};

use everytest_language::Name;
use serde::Deserialize;
use serde_json::{Value as Json, json};

use super::{
    World,
    browser::{Locator, Params, failed, params, parsed, sent},
    selector::{self, Part},
    value::{Fields, Flow, Value},
};

/// The root of a document, also where it is no usual page.
pub const ROOT: &str = "body,frameset,:root:not(html)";

/// Ways to the frames that agents were shown, in the order of their numbers: `f1e2` is the element `e2` of the first.
#[derive(Default)]
pub struct Shown(RefCell<Vec<Vec<Part>>>);

impl Shown {
    /// The number of a frame, or the one it can have.
    fn number(&self, frame: &[Part]) -> usize {
        let known = self.0.borrow();
        known.iter().position(|known| known == frame).unwrap_or(known.len()) + 1
    }

    /// The frame answers to `prefix` now, unless it had another one before.
    fn meet(&self, frame: &[Part], prefix: &str) {
        let number = self.number(frame);
        let mut known = self.0.borrow_mut();
        if number > known.len() && prefix == format!("f{number}") {
            known.push(frame.to_vec());
        }
    }

    /// Where an element is that is called by a reference of a frame.
    pub fn resolve(&self, parts: Vec<Part>) -> Vec<Part> {
        let known = self.0.borrow();
        let find = || {
            let called = parts.first().filter(|part| part["kind"] == "ref")?["value"].as_str()?;
            let (number, element) = called.strip_prefix('f')?.split_once('e')?;
            let frame = known.get(number.parse::<usize>().ok()?.checked_sub(1)?)?;
            let mut found = frame.clone();
            found.push(called_by(&format!("e{element}")));
            found.extend_from_slice(&parts[1..]);
            Some(found)
        };
        find().unwrap_or(parts)
    }
}

pub fn called_by(reference: &str) -> Part {
    json!({ "kind": "ref", "value": reference })
}

#[derive(Deserialize)]
struct Look {
    /// A text, or a list of items.
    shown: Json,
    base: String,
    /// What the references in it start with.
    prefix: String,
    /// The references of the frames in it, and how deep they are.
    frames: Vec<(String, u32)>,
}

/// Puts what a frame shows below the frame.
fn put_in(shown: &mut Json, reference: &str, inner: Json, base: &str) {
    match (shown, inner) {
        (Json::String(outer), Json::String(inner)) => {
            let mark = format!("[ref={reference}]");
            let is_it = |line: &&str| line.trim_start().starts_with("- iframe") && line.contains(&mark);
            let Some(line) = outer.lines().find(is_it).map(ToOwned::to_owned) else { return };
            let indent = " ".repeat(line.len() - line.trim_start().len() + 2);
            let mut lines = vec![format!("{line}:"), format!("{indent}- /baseURI: {base}")];
            lines.extend(inner.lines().map(|line| format!("{indent}{line}")));
            *outer = outer.replacen(&line, &lines.join("\n"), 1);
        }
        (Json::Array(items), inner) => {
            for item in items {
                if item["ref"] == reference {
                    item["baseURI"] = base.into();
                    if inner.as_array().is_some_and(|inner| !inner.is_empty()) {
                        item["children"] = inner;
                    }
                    return;
                }
                if let Some(children) = item.get_mut("children") {
                    put_in(children, reference, inner.clone(), base);
                }
            }
        }
        _ => {}
    }
}

impl Locator {
    pub async fn look(&self, world: &World, method: &Name, given: &Fields) -> Flow<Value> {
        let answer = self.act(world, method, "read", self.question(method), given, "").await?;
        let look = parsed(answer.as_ref()).map_err(|error| failed(&self.title, &error))?;
        Ok(Value::from_json(&self.look_inside(world, method, given, look).await))
    }

    fn question(&self, method: &Name) -> Params {
        let is_json = &**method == "ariaSnapshotJSON";
        params([("property", "aria".into()), ("json", is_json.into()), ("prefix", self.prefix().into())])
    }

    /// The document it is in.
    fn document(&self) -> &[Part] {
        let end = self.parts.iter().rposition(|part| part["kind"] == "frame").map_or(0, |at| at + 1);
        &self.parts[..end]
    }

    /// What references to elements of its document start with.
    fn prefix(&self) -> String {
        let document = self.document();
        if document.is_empty() { String::new() } else { format!("f{}", self.page.shown.number(document)) }
    }

    fn look_inside<'a>(
        &'a self,
        world: &'a World,
        method: &'a Name,
        given: &'a Fields,
        look: Look,
    ) -> Pin<Box<dyn Future<Output = Json> + 'a>> {
        Box::pin(async move {
            let Look { mut shown, frames, prefix, .. } = look;
            self.page.shown.meet(self.document(), &prefix);
            let mut looks = Vec::new();
            for (reference, depth) in frames {
                let mut parts = self.document().to_vec();
                parts.extend([called_by(&reference), json!({ "kind": "frame" }), selector::css(ROOT)]);
                let inner = Self { parts, ..self.clone() };
                let mut given = given.clone();
                if let Some(limit) = given.get("depth").and_then(Value::as_number).filter(|limit| *limit > 0.0) {
                    given.insert("depth".into(), (limit - f64::from(depth) - 1.0).into());
                }
                let mut asked = sent(&given);
                asked.extend(inner.question(method));
                asked.insert("target".to_owned(), inner.parts.clone().into());
                // A frame that is gone by now stays empty.
                let answer = inner.page.ask(world, "read", asked, given.get("timeout").and_then(Value::as_number)).await;
                if let Ok(look) = answer.and_then(|answer| parsed::<Look>(answer.as_ref())) {
                    self.page.shown.meet(inner.document(), &look.prefix);
                    looks.push((reference, inner, given, look));
                }
            }
            // All of them have their numbers before those inside them.
            for (reference, inner, given, look) in looks {
                let base = look.base.clone();
                let inside = inner.look_inside(world, method, &given, look).await;
                put_in(&mut shown, &format!("{prefix}{reference}"), inside, &base);
            }
            shown
        })
    }
}
