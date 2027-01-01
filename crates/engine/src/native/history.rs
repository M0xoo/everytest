//! What a page logged, asked for and got wrong so far, and what it has stored.

use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    rc::Rc,
};

use everytest_language::Name;
use serde_json::json;

use super::{
    World,
    browser::{Page, argument, params, plain},
    value::{Flow, Host, Local, Stop, Value},
};

/// How much of each kind is remembered.
const ROOM: usize = 200;

/// The methods that ask for it, and what has to be watched from the start for them.
const NEEDS: &[(&str, &str)] = &[("consoleMessages", "console"), ("pageErrors", "pageerror"), ("requests", "request")];

/// The events that every page has to tell when a test file calls `methods`.
pub fn needed_by<'m>(methods: impl Iterator<Item = &'m Name>) -> Vec<Name> {
    let needed = methods.filter_map(|method| NEEDS.iter().find(|(name, _)| *name == &**method));
    needed.map(|(_, event)| (*event).into()).collect()
}

struct Entry {
    event: Name,
    document: u64,
    value: Value,
}

#[derive(Default)]
pub struct History {
    entries: RefCell<VecDeque<Entry>>,
    /// How many documents the page has shown.
    documents: Cell<u64>,
}

impl History {
    pub fn note(&self, event: &str, value: &Value) {
        if !NEEDS.iter().any(|(_, needed)| *needed == event) {
            return;
        }
        let mut entries = self.entries.borrow_mut();
        let is_same = |entry: &Entry| &*entry.event == event;
        if entries.iter().filter(|entry| is_same(entry)).count() == ROOM
            && let Some(oldest) = entries.iter().position(is_same)
        {
            entries.remove(oldest);
        }
        entries.push_back(Entry { event: event.into(), document: self.documents.get(), value: value.clone() });
    }

    pub fn turn(&self) {
        self.documents.set(self.documents.get() + 1);
    }

    /// Pages and what they told know each other.
    pub fn forget(&self) {
        self.entries.borrow_mut().clear();
    }

    /// Answers the methods about it; nothing if `method` is not one of them.
    pub fn call(&self, world: &World, method: &str, given: &Value) -> Option<Value> {
        let (event, clears) = match method {
            "clearConsoleMessages" => ("console", true),
            "clearPageErrors" => ("pageerror", true),
            _ => (NEEDS.iter().find(|(name, _)| *name == method)?.1, false),
        };
        // It would be shorter when the test goes on without its first steps.
        world.cannot_repeat();
        if clears {
            self.entries.borrow_mut().retain(|entry| &*entry.event != event);
            return Some(Value::Undefined);
        }
        let is_all = event == "request" || given.field("filter").as_text().is_some_and(|filter| &**filter == "all");
        let entries = self.entries.borrow();
        let wanted = entries.iter().filter(|entry| &*entry.event == event && (is_all || entry.document == self.documents.get()));
        Some(Value::list(wanted.map(|entry| entry.value.clone())))
    }
}

/// `page.localStorage` or `page.sessionStorage`.
pub struct Storage {
    pub page: Rc<Page>,
    pub name: &'static str,
}

impl Host for Storage {
    fn kind(&self) -> &'static str {
        self.name
    }

    fn call(self: Rc<Self>, world: Rc<World>, method: Name, arguments: Vec<Value>) -> Local<Flow<Value>> {
        Box::pin(async move {
            let name = self.name;
            let work = match &*method {
                "getItem" => "storage.getItem(key)",
                "setItem" => "storage.setItem(key, value)",
                "removeItem" => "storage.removeItem(key)",
                "clear" => "storage.clear()",
                "items" => "Object.keys(storage).map((name) => ({ name, value: storage.getItem(name) }))",
                _ => return Err(Stop::gap(format_args!("{name}.{method}()"))),
            };
            let given: Vec<_> = arguments.iter().map(Value::to_text).collect();
            let function = format!("([key, value]) => {{ const storage = {name}; return {work}; }}");
            let title = || format!("page.{name}.{method}({})", argument(&arguments, 0).as_text().map_or("", |key| &**key));
            let asked = params([("function", function.into()), ("argument", json!(given))]);
            let answer = plain(self.page.step(&world, title, "evaluate", asked, None).await?);
            Ok(match &*method {
                "getItem" if answer.is_nothing() => Value::Null,
                "getItem" | "items" => answer,
                _ => Value::Undefined,
            })
        })
    }
}

pub const METHODS: &[&str] = &[
    "clearConsoleMessages",
    "clearPageErrors",
    "consoleMessages",
    "getItem",
    "items",
    "pageErrors",
    "removeItem",
    "requests",
    "setItem",
];
