//! Values of a page that stay there, held by the test.

use std::{rc::Rc, sync::Arc};

use everytest_language::{Function, Name};
use everytest_protocol::Json;
use serde::Deserialize;
use serde_json::json;

use super::{
    World,
    browser::{Locator, Page, Params, argument, failed, options, params, parsed},
    builtins::Collection,
    frames::Frame,
    selector::{self, Part},
    value::{Flow, Host, Local, Scope, Stop, Value},
    values::{number, pack_with, unpack},
};

/// JavaScript that calls what the test passed. `given` are its arguments, made of `argument`, the `elements` that
/// were found, and the `handles`.
pub struct PageCall<'a> {
    pub function: &'a Value,
    pub given: &'a str,
    pub argument: Value,
    /// Handles before those in the argument.
    pub handles: Vec<Rc<JsHandle>>,
    /// The answer stays in the page.
    pub keep: bool,
    /// Called until it answers with something, this many milliseconds apart, or whenever the page is drawn.
    pub polling: Option<Option<f64>>,
}

impl<'a> PageCall<'a> {
    pub fn new(function: &'a Value, given: &'a str, argument: Value) -> Self {
        Self { function, given, argument, handles: Vec::new(), keep: false, polling: None }
    }

    pub fn params(self, world: &World) -> Flow<Params> {
        let code = match self.function {
            Value::Text(expression) => format!("({expression}\n)"),
            function => format!("({}\n)({})", code_of(world, function)?, self.given),
        };
        let mut handles = self.handles;
        let argument = pack_with(&self.argument, &mut handles);
        let function = match self.polling {
            Some(pause) => repeat(&code, pause, self.keep),
            None => wrap(&code, handles.len(), self.keep),
        };
        // What is not an object is as good in the page as it is here.
        let objects: Vec<_> = handles.iter().map(|handle| handle.object.clone()).collect();
        let objects = objects.into_iter().collect::<Option<Vec<_>>>().ok_or_else(|| Stop::error("JSHandle is disposed!"))?;
        let mut asked = params([("function", function.into()), ("argument", argument), ("keep", self.keep.into())]);
        if !objects.is_empty() {
            asked.insert("handles".to_owned(), objects.into());
        }
        Ok(asked)
    }
}

fn wrap(code: &str, handles: usize, keep: bool) -> String {
    let values = include_str!("values.js");
    let answer = if keep { format!("await {code}") } else { format!("pack(await {code})") };
    format!(
        "async (packed, ...elements) => {{ {values}\nconst handles = elements.splice(elements.length - {handles}); \
         const argument = unpack(packed, handles); return {answer}; }}"
    )
}

/// Answers `null` when the time is over.
fn repeat(code: &str, pause: Option<f64>, keep: bool) -> String {
    let values = include_str!("values.js");
    let pause = match pause {
        Some(pause) => format!("$real.setTimeout(resolve, {pause})"),
        None => "{ $real.requestAnimationFrame(resolve); $real.setTimeout(resolve, 100); }".to_owned(),
    };
    format!(
        "async (packed, left, ...handles) => {{ {values}
            const argument = unpack(packed, handles);
            const $page = {{
                setTimeout: (...given) => setTimeout(...given),
                requestAnimationFrame: (then) => requestAnimationFrame(then),
                now: () => performance.now(),
            }};
            const $real = globalThis.__everytestClock?.real ?? $page;
            const end = $real.now() + left;
            for (;;) {{
                const value = await {code};
                if (value) return {keep} ? value : true;
                if ($real.now() >= end) return null;
                await new Promise((resolve) => {pause});
            }}
        }}"
    )
}

/// A function of the test as JavaScript that takes one argument, packed.
pub fn in_page(world: &World, function: &Value) -> Flow<String> {
    Ok(wrap(&format!("({}\n)(argument)", code_of(world, function)?), 0, false))
}

/// The JavaScript of a function for the page.
pub fn code_of(world: &World, function: &Value) -> Flow<Name> {
    match function {
        Value::InPage(source) => Ok(Arc::clone(source)),
        Value::Function(closure) => code_in(world, &closure.function, &closure.scope),
        _ => Err(Stop::gap("giving the page something that is no function of the test")),
    }
}

/// The JavaScript of a function that was written in the file of `scope`.
pub fn code_in(world: &World, function: &Function, scope: &Scope) -> Flow<Name> {
    let source = world.modules.source(scope.file());
    let code = source.get(function.span.start..function.span.end).and_then(everytest_playwright::function_for_page);
    code.map(Name::from).ok_or_else(|| Stop::gap("giving the page this kind of function"))
}

/// What the plugin says about an answer that stayed in the page.
#[derive(Deserialize)]
struct Kept {
    object: Option<String>,
    value: Option<serde_json::Value>,
    unserializable: Option<String>,
    is_undefined: bool,
    is_element: bool,
    shown: Option<String>,
    frame: Option<String>,
}

pub struct JsHandle {
    page: Rc<Page>,
    frame: Option<String>,
    /// Nothing for what is not an object, which `value` is then.
    pub object: Option<String>,
    pub value: Value,
    is_element: bool,
    shown: String,
}

impl JsHandle {
    pub fn read(world: &World, page: &Rc<Page>, reply: Option<&Json>) -> Flow<Rc<Self>> {
        // Nobody could find the same object again later.
        world.cannot_repeat();
        let kept: Option<Kept> = parsed(reply).map_err(|error| failed("evaluateHandle()", &error))?;
        let Some(kept) = kept else {
            let shown = "null".to_owned();
            return Ok(Rc::new(Self {
                page: Rc::clone(page),
                frame: None,
                object: None,
                value: Value::Null,
                is_element: false,
                shown,
            }));
        };
        Self::keep(page, kept)
    }

    /// One that the browser itself told about.
    pub fn told(world: &World, page: &Rc<Page>, frame: Option<&str>, sent: &serde_json::Value) -> Flow<Rc<Self>> {
        world.cannot_repeat();
        let text = |name: &str| sent[name].as_str().map(str::to_owned);
        let kept = Kept {
            object: text("objectId"),
            value: sent.get("value").cloned(),
            unserializable: text("unserializableValue"),
            is_undefined: sent["type"] == "undefined",
            is_element: sent["subtype"] == "node",
            shown: text("description"),
            frame: frame.map(str::to_owned),
        };
        Self::keep(page, kept)
    }

    fn keep(page: &Rc<Page>, kept: Kept) -> Flow<Rc<Self>> {
        let value = match (&kept.unserializable, &kept.value) {
            (Some(text), _) if !text.ends_with('n') => number(text),
            (Some(_), _) => return Err(Stop::gap("a whole number without limits")),
            (None, Some(value)) => Value::from_json(value),
            (None, None) if kept.is_undefined => Value::Undefined,
            (None, None) => Value::Null,
        };
        let shown = kept.shown.unwrap_or_else(|| value.label());
        let shown = if kept.is_element { format!("JSHandle@{shown}") } else { shown };
        Ok(Rc::new(Self {
            page: Rc::clone(page),
            frame: kept.frame,
            object: kept.object,
            value,
            is_element: kept.is_element,
            shown,
        }))
    }

    /// As the test gets it, with `null` for what is not there.
    fn or_null(self: Rc<Self>) -> Value {
        if self.object.is_some() { Value::Host(self) } else { Value::Null }
    }

    fn locator(&self) -> Locator {
        let part = json!({ "kind": "node", "object": self.object, "frame": self.frame });
        Locator { page: Rc::clone(&self.page), parts: vec![part], title: "elementHandle".to_owned() }
    }

    /// Runs a function of the test on it.
    async fn evaluate(self: &Rc<Self>, world: &World, function: &Value, argument: Value, keep: bool) -> Flow<Option<Json>> {
        if self.object.is_none() {
            let given = Value::list([self.value.clone(), argument]);
            let call = PageCall { keep, ..PageCall::new(function, "...argument", given) };
            return self.ask(world, "evaluate", call.params(world)?).await;
        }
        let call = PageCall { handles: vec![Rc::clone(self)], keep, ..PageCall::new(function, "handles[0], argument", argument) };
        self.ask(world, "evaluate", call.params(world)?).await
    }

    async fn ask(&self, world: &World, action: &str, mut asked: Params) -> Flow<Option<Json>> {
        if let Some(frame) = &self.frame {
            asked.insert("within".to_owned(), json!([{ "kind": "frame", "id": frame }]));
        }
        let kind = self.kind();
        self.page.step(world, || format!("{kind}.{action}()"), action, asked, None).await
    }

    async fn json(self: &Rc<Self>, world: &World) -> Flow<Value> {
        if self.object.is_none() {
            return Ok(self.value.clone());
        }
        let itself = Value::InPage("(value) => value".into());
        Ok(unpack(self.evaluate(world, &itself, Value::Undefined, false).await?.as_ref()))
    }

    async fn property(self: &Rc<Self>, world: &World, name: &Value) -> Flow<Rc<Self>> {
        let read = Value::InPage("(value, name) => value[name]".into());
        Self::read(world, &self.page, self.evaluate(world, &read, name.clone(), true).await?.as_ref())
    }
}

/// The elements that `locator` finds now, which the test holds on to.
pub async fn hold_all(world: &World, locator: &Locator) -> Flow<Vec<Rc<JsHandle>>> {
    let list = Value::InPage("(elements) => elements".into());
    let call = PageCall { keep: true, ..PageCall::new(&list, "elements", Value::Undefined) };
    let mut asked = call.params(world)?;
    asked.insert("all".to_owned(), true.into());
    let list = locator.act(world, "elementHandles", "evaluate", asked, &options(None), "").await?;
    let list = JsHandle::read(world, &locator.page, list.as_ref())?;
    let count = super::builtins::index(&list.property(world, &"length".into()).await?.value).unwrap_or(0);
    let mut held = Vec::new();
    for index in 0..count {
        #[expect(clippy::cast_precision_loss, reason = "nobody has that many elements")]
        held.push(list.property(world, &(index as f64).into()).await?);
    }
    list.release(world).await;
    Ok(held)
}

/// The first element that `locator` finds now, or `null`.
pub async fn hold_first(world: &World, locator: &Locator) -> Flow<Value> {
    let first = Value::InPage("(elements) => elements[0] ?? null".into());
    let call = PageCall { keep: true, ..PageCall::new(&first, "elements", Value::Undefined) };
    let mut asked = call.params(world)?;
    asked.insert("all".to_owned(), true.into());
    let element = locator.act(world, "elementHandle", "evaluate", asked, &options(None), "").await?;
    Ok(JsHandle::read(world, &locator.page, element.as_ref())?.or_null())
}

impl JsHandle {
    async fn release(&self, world: &World) {
        if let Some(object) = &self.object {
            // Whatever goes wrong here, the page has forgotten it.
            let _ = self.page.tell_plugin(world, "release", json!({ "object": object, "frame": self.frame })).await;
        }
    }
}

impl Host for JsHandle {
    fn kind(&self) -> &'static str {
        if self.is_element { "elementHandle" } else { "jsHandle" }
    }

    fn describe(&self) -> String {
        self.shown.clone()
    }

    fn call(self: Rc<Self>, world: Rc<World>, method: Name, arguments: Vec<Value>) -> Local<Flow<Value>> {
        Box::pin(async move {
            let (first, second) = (argument(&arguments, 0), argument(&arguments, 1));
            Ok(match &*method {
                "evaluate" => unpack(self.evaluate(&world, &first, second, false).await?.as_ref()),
                "evaluateHandle" => {
                    let kept = self.evaluate(&world, &first, second, true).await?;
                    Value::Host(Self::read(&world, &self.page, kept.as_ref())?)
                }
                "jsonValue" => self.json(&world).await?,
                "getProperties" => {
                    let names = Value::InPage("(value) => Object.keys(value)".into());
                    let names = unpack(self.evaluate(&world, &names, Value::Undefined, false).await?.as_ref());
                    let names = if let Value::List(names) = names { names.borrow().clone() } else { Vec::new() };
                    let mut members = Vec::new();
                    for name in names {
                        let member = self.property(&world, &name).await?;
                        members.push((name, Value::Host(member as _)));
                    }
                    Value::Host(Rc::new(Collection::map(members)))
                }
                "getProperty" => Value::Host(self.property(&world, &first).await?),
                "asElement" => {
                    if self.is_element {
                        Value::Host(self)
                    } else {
                        Value::Null
                    }
                }
                "dispose" => {
                    self.release(&world).await;
                    Value::Undefined
                }
                "toString" => self.shown.as_str().into(),
                _ if !self.is_element => return Err(Stop::gap(format_args!("jsHandle.{method}()"))),
                "ownerFrame" => Value::Host(Frame::of(&self.page, self.frame.as_deref())),
                "contentFrame" => {
                    let asked = json!({ "object": self.object, "frame": self.frame });
                    let reply = self.page.tell_plugin(&world, "content_frame", asked).await?;
                    let id: Option<String> = parsed(reply.as_ref()).map_err(|error| failed("contentFrame()", &error))?;
                    id.map_or(Value::Null, |id| Value::Host(Frame::of(&self.page, Some(&id))))
                }
                "$" | "$$" | "$eval" | "$$eval" | "waitForSelector" => {
                    let shown = first.label();
                    let mut parts: Vec<Part> = selector::parse(&shown, &world.selectors)?;
                    if &*method == "$eval" || &*method == "waitForSelector" {
                        parts.push(json!({ "kind": "nth", "index": 0 }));
                    }
                    let mut locator = self.locator();
                    locator.parts.extend(parts);
                    let rest = arguments.into_iter().skip(1).collect();
                    match &*method {
                        "$" => hold_first(&world, &locator).await?,
                        "$$" => Value::list(hold_all(&world, &locator).await?.into_iter().map(|held| Value::Host(held as _))),
                        "$eval" => Rc::new(locator).call(world, "evaluate".into(), rest).await?,
                        "$$eval" => Rc::new(locator).call(world, "evaluateAll".into(), rest).await?,
                        _ => wait_for(&world, locator, rest).await?,
                    }
                }
                "waitForElementState" => {
                    let matcher = match &*first.to_text() {
                        "visible" => ("toBeVisible", false),
                        "hidden" => ("toBeVisible", true),
                        "enabled" => ("toBeEnabled", false),
                        "disabled" => ("toBeEnabled", true),
                        "editable" => ("toBeEditable", false),
                        _ => return Err(Stop::gap("waiting until an element is stable")),
                    };
                    let asked = params([("matcher", matcher.0.into()), ("not", matcher.1.into())]);
                    self.locator().act(&world, &method, "expect", asked, &options(Some(&second)), "").await?;
                    Value::Undefined
                }
                _ => return Rc::new(self.locator()).call(world, method, arguments).await,
            })
        })
    }
}

/// What `waitForSelector` does: waits, and holds the element when the test uses the answer.
pub async fn wait_for(world: &Rc<World>, locator: Locator, given: Vec<Value>) -> Flow<Value> {
    let is_wanted = world.is_answer_used();
    let state = argument(&given, 0).field("state");
    let locator = Rc::new(locator);
    Rc::clone(&locator).call(Rc::clone(world), "waitFor".into(), given).await?;
    if !is_wanted || state.as_text().is_some_and(|state| matches!(&**state, "hidden" | "detached")) {
        return Ok(if is_wanted { Value::Null } else { Value::Undefined });
    }
    hold_first(world, &locator).await
}
