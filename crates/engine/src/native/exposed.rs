//! Functions of a test that its pages can call.

use std::{cell::RefCell, rc::Rc};

use everytest_language::Name;
use serde::Deserialize;
use serde_json::{Value as Json, json};

use super::{
    World,
    browser::Page,
    frames::Frame,
    interpret::call_and_wait,
    sockets,
    value::{Fields, Flow, Host, Local, Stop, Value},
    values::{pack, visit},
};

const EXPOSE: &str = include_str!("expose.js");
const ANSWER: &str = "({ id, value, error }) => {
    const { waiting } = globalThis.__everytest;
    const { resolve, reject } = waiting.get(id) ?? {};
    waiting.delete(id);
    if (error) reject?.(unpack(error, []));
    else resolve?.(unpack(value, []));
}";

/// What a function gets before the arguments that the page gave it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Nothing,
    /// The page, its context and the frame.
    Described,
    /// A [`Caller`].
    Caller,
}

/// Where in which page a function was called.
pub struct Caller {
    pub page: Rc<Page>,
    pub context: String,
}

impl Host for Caller {
    fn kind(&self) -> &'static str {
        "caller"
    }

    fn call(self: Rc<Self>, _: Rc<World>, method: Name, _: Vec<Value>) -> Local<Flow<Value>> {
        Box::pin(std::future::ready(Err(Stop::gap(format_args!("caller.{method}()")))))
    }
}

struct Known {
    name: Name,
    function: Value,
    source: Source,
}

/// The functions that a page, or every page of a context, can call.
#[derive(Default)]
pub struct Exposed(RefCell<Vec<Known>>);

impl Exposed {
    pub fn add(&self, name: &str, function: Value, source: Source) {
        self.0.borrow_mut().push(Known { name: name.into(), function, source });
    }

    pub fn has(&self, name: &str) -> bool {
        self.0.borrow().iter().any(|known| &*known.name == name)
    }

    fn find(&self, name: &str) -> Option<(Value, Source)> {
        self.0.borrow().iter().find(|known| &*known.name == name).map(|known| (known.function.clone(), known.source))
    }

    /// The scripts that put them into a page.
    pub fn scripts(&self) -> Vec<String> {
        self.0.borrow().iter().map(|known| script(&known.name)).collect()
    }
}

/// `function`, which can use `pack` and `unpack`.
fn with_values(function: &str) -> String {
    format!("(given) => {{ {}\nreturn ({function}\n)(given); }}", include_str!("values.js"))
}

pub fn script(name: &str) -> String {
    let more = if name == sockets::LINE { sockets::SCRIPT } else { "" };
    format!("({})({});\n{more}", with_values(EXPOSE), json!(name))
}

/// A call that a page made.
#[derive(Deserialize)]
struct Call {
    name: String,
    id: u64,
    given: Json,
}

/// Answers a call of a page.
pub async fn answer(world: Rc<World>, page: Rc<Page>, told: Json) {
    let Some(Ok(call)) = told["payload"].as_str().map(serde_json::from_str::<Call>) else { return };
    let owners = [&page.exposed, &page.context.exposed];
    let Some((function, source)) = owners.iter().find_map(|exposed| exposed.find(&call.name)) else { return };
    let work = async {
        let mut arguments = match visit(&call.given, &mut Vec::new(), &|_| Ok(Value::Undefined))? {
            Value::List(given) => given.borrow().clone(),
            _ => Vec::new(),
        };
        if source == Source::Caller {
            let context = told["context"].as_str().unwrap_or_default().to_owned();
            arguments.insert(0, Value::Host(Rc::new(Caller { page: Rc::clone(&page), context })));
        }
        if source == Source::Described {
            let parts: [(&str, Rc<dyn Host>); 3] = [
                ("page", Rc::clone(&page) as _),
                ("context", Rc::clone(&page.context) as _),
                ("frame", Frame::of(&page, told["frame"].as_str())),
            ];
            let parts: Fields = parts.into_iter().map(|(name, part)| (name.into(), Value::Host(part))).collect();
            arguments.insert(0, Value::object(parts));
        }
        call_and_wait(&world, &function, arguments).await
    };
    let answer = match work.await {
        Ok(value) => json!({ "id": call.id, "value": pack(&value) }),
        Err(Stop::Thrown(thrown)) => json!({ "id": call.id, "error": pack(&thrown) }),
        Err(_) => return,
    };
    let asked = json!({ "context": told["context"], "function": with_values(ANSWER), "argument": answer });
    // A page that is gone needs no answer.
    let _ = page.tell_plugin(&world, "answer_call", asked).await;
}
