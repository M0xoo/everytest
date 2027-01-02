//! `expect` and everything it can check.

use std::{any::Any, cell::RefCell, rc::Rc, sync::Arc, time::Duration};

use everytest_language::Name;
use everytest_protocol::{mask::HIDDEN, phase};
use tokio::time::{Instant, sleep};

use super::{
    World,
    bridge::{self, Remote, only_local},
    browser::{Check, Locator, Page, check},
    builtins,
    interpret::{call, call_and_wait, finish, wait},
    plugin::Subject,
    request::ApiResponse,
    snapshots,
    steps::{Pauses, record, spend},
    value::{ClassValue, Fields, Flow, Host, Local, Stop, Thrown, Value},
};

/// Every method below, for telling whether a file can run before it does.
pub const METHODS: &[&str] = &[
    "any",
    "anything",
    "arrayContaining",
    "arrayOf",
    "closeTo",
    "configure",
    "extend",
    "objectContaining",
    "poll",
    "soft",
    "stringContaining",
    "stringMatching",
    "toBe",
    "toBeAttached",
    "toBeChecked",
    "toBeCloseTo",
    "toBeDefined",
    "toBeDisabled",
    "toBeEditable",
    "toBeEmpty",
    "toBeEnabled",
    "toBeFalsy",
    "toBeFocused",
    "toBeGreaterThan",
    "toBeGreaterThanOrEqual",
    "toBeHidden",
    "toBeInViewport",
    "toBeInstanceOf",
    "toBeLessThan",
    "toBeLessThanOrEqual",
    "toBeNaN",
    "toBeNull",
    "toBeOK",
    "toBeTruthy",
    "toBeUndefined",
    "toBeVisible",
    "toContain",
    "toContainClass",
    "toContainEqual",
    "toContainText",
    "toEqual",
    "toHaveAccessibleDescription",
    "toHaveAccessibleErrorMessage",
    "toHaveAccessibleName",
    "toHaveAttribute",
    "toHaveCSS",
    "toHaveClass",
    "toHaveCount",
    "toHaveId",
    "toHaveJSProperty",
    "toHaveLength",
    "toHaveProperty",
    "toHaveRole",
    "toHaveScreenshot",
    "toHaveText",
    "toHaveTitle",
    "toHaveURL",
    "toHaveValue",
    "toHaveValues",
    "toMatch",
    "toMatchAriaSnapshot",
    "toMatchObject",
    "toMatchSnapshot",
    "toPass",
    "toStrictEqual",
    "toThrow",
    "toThrowError",
];

fn argument(arguments: &[Value], at: usize) -> Value {
    arguments.get(at).cloned().unwrap_or_default()
}

// --- values that stand for others ---

/// `expect.any(String)` and the like, which equal whatever fits them.
struct Fits {
    name: &'static str,
    not: bool,
    arguments: Vec<Value>,
}

impl Fits {
    fn accepts(&self, value: &Value) -> bool {
        let wanted = argument(&self.arguments, 0);
        let fits = match self.name {
            "anything" => !value.is_nothing(),
            "any" => match (&wanted, value) {
                (Value::Native(native), Value::Text(_)) => native.name == "String",
                (Value::Native(native), Value::Number(_)) => native.name == "Number",
                (Value::Native(native), Value::Bool(_)) => native.name == "Boolean",
                (Value::Native(native), value) if matches!(native.name, "Object" | "Function" | "BigInt" | "Symbol") => {
                    value.type_name() == native.name.to_lowercase()
                }
                _ => is_made_by(value, &wanted).unwrap_or(false),
            },
            "arrayContaining" => {
                let Value::List(wanted) = &wanted else { return false };
                let is_in = |items: &[Value], wanted: &Value| items.iter().any(|item| equals(item, wanted, false));
                wanted.borrow().is_empty()
                    || matches!(value, Value::List(items) if wanted.borrow().iter().all(|wanted| is_in(&items.borrow(), wanted)))
            }
            "arrayOf" => match value {
                Value::List(items) => items.borrow().iter().all(|item| equals(item, &wanted, false)),
                _ => false,
            },
            "objectContaining" => {
                let Value::Object(wanted) = &wanted else { return false };
                // `expect.not.objectContaining()` does not fit these either.
                if value.type_name() != "object" || matches!(value, Value::List(_)) {
                    return false;
                }
                let wanted = wanted.fields.borrow();
                wanted.iter().all(|(name, wanted)| held(value, name).is_some_and(|held| equals(&held, wanted, false)))
            }
            "stringContaining" => value.as_text().is_some_and(|text| text.contains(&wanted.to_text())),
            "stringMatching" => value.as_text().is_some_and(|text| matches(&wanted, text)),
            _ => match (value, &wanted) {
                (Value::Number(value), Value::Number(wanted)) => is_close(*value, *wanted, self.arguments.get(1)),
                _ => return false,
            },
        };
        fits != self.not
    }
}

impl Host for Fits {
    fn kind(&self) -> &'static str {
        self.name
    }
    fn call(self: Rc<Self>, _: Rc<World>, method: Name, _: Vec<Value>) -> Local<Flow<Value>> {
        Box::pin(std::future::ready(Err(Stop::missing(&method))))
    }
    /// For a plugin, which has to compare by itself.
    fn to_json(&self) -> Option<serde_json::Value> {
        let wanted = match self.arguments.first() {
            Some(Value::Native(native)) if matches!(native.name, "Array" | "Boolean" | "Number" | "Object" | "String") => {
                native.name.into()
            }
            Some(wanted) => wanted.to_json()?,
            None => serde_json::Value::Null,
        };
        let digits = self.arguments.get(1).and_then(Value::as_number);
        Some(serde_json::json!({ "fits": self.name, "wanted": wanted, "digits": digits, "not": self.not }))
    }

    fn parts(&self) -> &[Value] {
        if self.name == "any" { &[] } else { &self.arguments }
    }

    fn describe(&self) -> String {
        let arguments: Vec<_> = self
            .arguments
            .iter()
            .map(|value| if let Value::Native(native) = value { native.name.to_owned() } else { value.show() })
            .collect();
        format!("{}{}({})", if self.not { "not." } else { "" }, self.name, arguments.join(", "))
    }
}

const FITS: [&str; 8] =
    ["any", "anything", "arrayContaining", "arrayOf", "closeTo", "objectContaining", "stringContaining", "stringMatching"];

fn fits(name: &str, not: bool, mut arguments: Vec<Value>) -> Flow<Value> {
    let Some(name) = FITS.into_iter().find(|known| *known == name) else {
        return Err(Stop::gap(format_args!("expect.{name}()")));
    };
    let wanted = argument(&arguments, 0);
    let is_kind = wanted.type_name() == "function";
    let needed = match (name, &wanted) {
        ("any", Value::Function(_)) => return Err(Stop::gap("expect.any() with a function")),
        ("any", _) if !is_kind => "a class",
        ("arrayContaining", wanted) if !matches!(wanted, Value::List(_)) => "a list",
        ("objectContaining", wanted) if wanted.type_name() != "object" || wanted.is_nothing() => "an object",
        ("stringContaining", wanted) if !matches!(wanted, Value::Text(_)) => "a text",
        ("stringMatching", wanted) if !matches!(wanted, Value::Text(_) | Value::Regex(_)) => "a text or a regular expression",
        ("closeTo", wanted) if !matches!(wanted, Value::Number(_)) => "a number",
        _ => "",
    };
    if !needed.is_empty() {
        return Err(Stop::type_error(format!("expect.{name}() needs {needed}, not {}", wanted.show())));
    }
    if name == "arrayOf" && is_kind {
        arguments = vec![fits("any", false, arguments)?];
    }
    Ok(Value::Host(Rc::new(Fits { name, not, arguments })))
}

// --- comparing ---

fn is_instance(value: &Value, class: &Rc<ClassValue>) -> bool {
    let object = match value {
        Value::Object(object) => object,
        Value::Error(error) if let Some(object) = &error.object => object,
        Value::Host(_) if let Some(remote) = value.as_host::<Remote>() => {
            return remote.own.get().is_some_and(|own| descends(Some(&own.class), class));
        }
        _ => return false,
    };
    descends(object.class.as_ref(), class)
}

fn descends(mut own: Option<&Rc<ClassValue>>, class: &Rc<ClassValue>) -> bool {
    while let Some(here) = own {
        if Rc::ptr_eq(here, class) {
            return true;
        }
        own = here.parent.as_ref();
    }
    false
}

/// How two values are compared.
#[derive(Clone, Copy)]
struct Way {
    /// Whether a field that is undefined differs from one that is missing.
    is_exact: bool,
    /// Whether objects have to be of the same class. Lists are compared exactly then.
    is_typed: bool,
    /// Whether what is received may have more fields.
    is_part: bool,
}

/// Whether two values mean the same. Unless `strict`, fields that are undefined count as missing.
pub fn equals(received: &Value, expected: &Value, strict: bool) -> bool {
    agree(received, expected, Way { is_exact: strict, is_typed: strict, is_part: false })
}

fn agree(received: &Value, expected: &Value, way: Way) -> bool {
    match (received.as_host::<Fits>(), expected.as_host::<Fits>()) {
        (None, Some(fits)) => return fits.accepts(received),
        (Some(fits), None) => return fits.accepts(expected),
        _ => {}
    }
    if received.is_identical(expected) {
        return true;
    }
    match (received, expected) {
        (_, Value::Object(expected)) if way.is_part => {
            let is_object = received.type_name() == "object";
            let has = |name: &Name, expected: &Value| held(received, name).is_some_and(|held| agree(&held, expected, way));
            expected.fields.borrow().iter().all(|(name, expected)| is_object && has(name, expected))
        }
        (Value::List(a), Value::List(b)) => {
            let way = Way { is_exact: way.is_exact || way.is_typed, ..way };
            let (a, b) = (a.borrow(), b.borrow());
            (0..a.len().max(b.len())).all(|at| fields_agree(a.get(at), b.get(at), way))
        }
        (Value::Object(a), Value::Object(b)) => {
            let same_class = match (&a.class, &b.class) {
                (Some(a), Some(b)) => Rc::ptr_eq(a, b),
                (None, None) => true,
                _ => false,
            };
            let (a, b) = (a.fields.borrow(), b.fields.borrow());
            (same_class || !way.is_typed)
                && b.iter().all(|(name, expected)| fields_agree(a.get(name), Some(expected), way))
                && a.iter().all(|(name, value)| b.contains_key(name) || fields_agree(Some(value), None, way))
        }
        (Value::Regex(a), Value::Regex(b)) => a.source == b.source && a.flags == b.flags,
        (Value::Error(a), Value::Error(b)) => a.message == b.message,
        (Value::Host(a), Value::Host(b)) if a.kind() == b.kind() && matches!(a.kind(), "Set" | "Map") => {
            let way = Way { is_exact: false, ..way };
            let is_map = a.kind() == "Map";
            let entries_agree = |a: &Value, b: &Value| match (a, b) {
                (Value::List(a), Value::List(b)) if is_map => {
                    a.borrow().iter().zip(b.borrow().iter()).all(|(a, b)| agree(a, b, way))
                }
                _ => agree(a, b, way),
            };
            match (builtins::iterate(received), builtins::iterate(expected)) {
                (Ok(a), Ok(b)) => a.len() == b.len() && a.iter().all(|a| b.iter().any(|b| entries_agree(a, b))),
                _ => a.describe() == b.describe(),
            }
        }
        (Value::Host(a), _) => a.is_equal(expected),
        _ => false,
    }
}

/// Whether what two objects or lists have at the same place agrees, where one of them may have nothing.
fn fields_agree(received: Option<&Value>, expected: Option<&Value>, way: Way) -> bool {
    match (received, expected) {
        (Some(received), Some(expected)) => agree(received, expected, way),
        (Some(only), None) | (None, Some(only)) => {
            let fits = || only.as_host::<Fits>().is_some_and(|fits| fits.accepts(&Value::Undefined));
            !way.is_exact && (matches!(only, Value::Undefined) || fits())
        }
        (None, None) => true,
    }
}

/// What a value has under a name, if anything.
fn held(value: &Value, name: &str) -> Option<Value> {
    match (value, name.parse::<usize>()) {
        (Value::Object(object), _) => object.fields.borrow().get(name).cloned(),
        (Value::List(list), Ok(at)) => list.borrow().get(at).cloned(),
        (other, _) => builtins::member(other, name).ok().filter(|found| !matches!(found, Value::Undefined)),
    }
}

fn matches(pattern: &Value, text: &str) -> bool {
    match pattern {
        Value::Regex(regex) => regex.matches(text),
        other => text.contains(&other.to_text()),
    }
}

fn is_close(a: f64, b: f64, digits: Option<&Value>) -> bool {
    let digits = digits.and_then(Value::as_number).unwrap_or(2.0);
    a == b || (a - b).abs() < 10_f64.powf(-digits) / 2.0
}

/// The value at a path such as `a.b[0]`.
fn at_path(value: &Value, path: &Value) -> Option<Value> {
    let steps: Vec<String> = match path {
        Value::Text(path) if path.is_empty() => vec![String::new()],
        Value::List(steps) => steps.borrow().iter().map(Value::to_text).collect(),
        other => other.to_text().split(['.', '[', ']']).filter(|step| !step.is_empty()).map(ToOwned::to_owned).collect(),
    };
    steps.iter().try_fold(value.clone(), |value, step| held(&value, step))
}

/// `value instanceof maker`
pub fn is_made_by(value: &Value, maker: &Value) -> Flow<bool> {
    Ok(match (maker, value) {
        (Value::Class(class), value) => is_instance(value, class),
        (Value::Native(maker), Value::Error(error)) => matches!(maker.name, "Error" | "Object") || kind(error) == maker.name,
        (Value::Native(maker), Value::List(_)) => matches!(maker.name, "Array" | "Object"),
        (Value::Native(maker), Value::Regex(_)) => matches!(maker.name, "RegExp" | "Object"),
        (Value::Native(maker), Value::Promise(_)) => matches!(maker.name, "Promise" | "Object"),
        (Value::Native(maker), Value::Host(_)) if let Some(remote) = value.as_host::<Remote>() => {
            remote.kind == maker.name || maker.name == "Object" || remote.is_error && maker.name == "Error"
        }
        (Value::Native(maker), Value::Host(host)) => host.kind() == maker.name || maker.name == "Object",
        (Value::Native(maker), value) if value.is_function() => matches!(maker.name, "Function" | "Object"),
        (Value::Native(maker), Value::Object(_)) => maker.name == "Object",
        (Value::Native(_), _) => false,
        (maker, _) if maker.is_function() => return Err(Stop::gap("`instanceof` with a function")),
        _ => return Err(Stop::type_error("Right-hand side of 'instanceof' is not callable")),
    })
}

/// The class of JavaScript's own that an error belongs to.
fn kind(error: &Thrown) -> &str {
    error.object.as_ref().and_then(|object| object.class.as_ref()?.error).unwrap_or(&error.name)
}

/// Whether what was thrown is what `toThrow()` asks for.
fn is_as_asked(thrown: &Value, asked: &Value) -> Flow<bool> {
    let own = match (thrown, thrown.field("message")) {
        (Value::Error(error), _) => Some(error.message.clone()),
        (_, Value::Text(message)) => Some(message.to_string()),
        _ => None,
    };
    let message = own.clone().unwrap_or_else(|| thrown.to_text());
    Ok(match asked {
        Value::Undefined => true,
        Value::Error(asked) => {
            let is_kind = match (thrown, asked.object.as_ref().and_then(|object| object.class.as_ref())) {
                (Value::Error(_), Some(class)) => is_instance(thrown, class),
                (Value::Error(thrown), None) => kind(asked) == "Error" || kind(thrown) == kind(asked),
                _ => true,
            };
            is_kind && own.as_ref() == Some(&asked.message)
        }
        Value::Object(_) | Value::List(_) => {
            matches!(asked.field("message"), Value::Text(asked) if own.as_deref() == Some(&*asked))
        }
        Value::Text(_) | Value::Regex(_) => matches(asked, &message),
        asked if asked.type_name() == "function" => is_made_by(thrown, asked)?,
        asked if let Some(fits) = asked.as_host::<Fits>() => fits.accepts(thrown),
        Value::Host(_) => matches(asked, &message),
        _ => return Err(unfit("toThrow", "a text, a regular expression, a class or an error", asked)),
    })
}

fn unfit(name: &str, needed: &str, given: &Value) -> Stop {
    Stop::type_error(format!("{name}() needs {needed}, not {}", given.show()))
}

/// Whether a plain value passes, or nothing if there is no such check.
fn passes(name: &str, received: &Value, arguments: &[Value]) -> Flow<Option<bool>> {
    let expected = argument(arguments, 0);
    let number = |value: &Value| match value {
        Value::Number(number) => Ok(*number),
        Value::Host(_) if value.type_name() == "bigint" && name != "toBeCloseTo" => Ok(value.to_number()),
        _ => Err(unfit(name, "numbers", value)),
    };
    let ordered = |holds: fn(&f64, &f64) -> bool| Ok(holds(&number(received)?, &number(&expected)?));
    let is_object = |value: &Value| value.type_name() == "object" && !value.is_nothing();
    let not_iterable = || Stop::type_error(format!("{} is not iterable", received.show()));
    Ok(Some(match name {
        "toBe" => received.is_identical(&expected),
        "toBeCloseTo" => is_close(number(received)?, number(&expected)?, arguments.get(1)),
        "toBeDefined" => !matches!(received, Value::Undefined),
        "toBeUndefined" => matches!(received, Value::Undefined),
        "toBeNull" => matches!(received, Value::Null),
        "toBeInstanceOf" => is_made_by(received, &expected)?,
        "toBeNaN" => received.as_number().is_some_and(f64::is_nan),
        "toBeTruthy" => received.is_true(),
        "toBeFalsy" => !received.is_true(),
        "toBeGreaterThan" => ordered(f64::gt)?,
        "toBeGreaterThanOrEqual" => ordered(f64::ge)?,
        "toBeLessThan" => ordered(f64::lt)?,
        "toBeLessThanOrEqual" => ordered(f64::le)?,
        "toContain" => match received {
            Value::Text(text) => match &expected {
                Value::Text(expected) => text.contains(&**expected),
                _ => return Err(unfit("toContain", "a text to look for in a text", &expected)),
            },
            other => builtins::iterate(other).map_err(|_| not_iterable())?.iter().any(|item| item.is_same(&expected)),
        },
        "toContainEqual" => {
            builtins::iterate(received).map_err(|_| not_iterable())?.iter().any(|item| equals(item, &expected, false))
        }
        "toEqual" => equals(received, &expected, false),
        "toStrictEqual" => equals(received, &expected, true),
        "toMatchObject" => match [received, &expected].into_iter().find(|value| !is_object(value)) {
            Some(value) => return Err(unfit(name, "objects", value)),
            None => agree(received, &expected, Way { is_exact: false, is_typed: false, is_part: true }),
        },
        "toHaveLength" => match (builtins::member(received, "length"), &expected) {
            (Ok(Value::Number(length)), Value::Number(expected)) if *expected >= 0.0 && expected.fract() == 0.0 => {
                length == *expected
            }
            (Ok(Value::Number(_)), _) => return Err(unfit(name, "a whole number", &expected)),
            _ => return Err(unfit(name, "something with a length", received)),
        },
        "toHaveProperty" if received.is_nothing() => return Err(unfit(name, "an object", received)),
        "toHaveProperty" if !matches!(&expected, Value::Text(_) | Value::List(_)) => {
            return Err(unfit(name, "a path", &expected));
        }
        "toHaveProperty" => match (at_path(received, &expected), arguments.get(1)) {
            (Some(found), Some(value)) => equals(&found, value, false),
            (found, _) => found.is_some(),
        },
        "toMatch" => match (received, &expected) {
            (Value::Text(text), Value::Text(_) | Value::Regex(_)) => matches(&expected, text),
            (Value::Text(_), _) => return Err(unfit(name, "a text or a regular expression", &expected)),
            _ => return Err(unfit(name, "a text", received)),
        },
        _ => return Ok(None),
    }))
}

// --- expect() ---

#[derive(Clone, Default)]
struct Settings {
    soft: bool,
    timeout: Option<f64>,
    message: Option<String>,
}

impl Settings {
    /// With what a call or `configure` says on top.
    fn with(&self, given: Option<&Value>) -> Self {
        let mut settings = self.clone();
        match given {
            Some(Value::Text(message)) => settings.message = Some(message.to_string()),
            Some(given @ Value::Object(_)) => {
                settings.timeout = given.field("timeout").as_number().or(settings.timeout);
                settings.message = given.field("message").as_text().map(ToString::to_string).or(settings.message);
                if !given.field("soft").is_nothing() {
                    settings.soft = given.field("soft").is_true();
                }
            }
            _ => {}
        }
        settings
    }
}

/// The function `expect`, possibly configured.
pub struct Expect {
    settings: Settings,
    matchers: Matchers,
    /// `expect.not`, which only makes values that stand for others.
    not: bool,
}

/// The checks of the project itself, by name.
pub type Matchers = Rc<RefCell<Fields>>;

thread_local! {
    /// The checks added to the plain `expect`, which all files of a worker share.
    static BASE: Matchers = Matchers::default();
}

impl Expect {
    pub fn base() -> Value {
        Self::with(BASE.with(Rc::clone))
    }

    fn with(matchers: Matchers) -> Value {
        Value::Host(Rc::new(Self { settings: Settings::default(), matchers, not: false }))
    }

    /// `expect.extend({ … })`. What is new is there for every `expect` that this one came from, too.
    fn extend(&self, given: &Value) -> Flow<Value> {
        let Value::Object(given) = given else { return Err(Stop::type_error("expect.extend() needs an object")) };
        let given = given.fields.borrow();
        if let Some((name, value)) = given.iter().find(|(_, matcher)| !matcher.is_function()) {
            let kind = value.type_name();
            let message = format!("expect.extend: `{name}` is not a valid matcher. Must be a function, is \"{kind}\"");
            return Err(Stop::type_error(message));
        }
        let new = given.iter().filter(|(name, _)| !METHODS.contains(&&***name));
        self.matchers.borrow_mut().extend(new.map(|(name, matcher)| (Arc::clone(name), matcher.clone())));
        let mut matchers = self.matchers.borrow().clone();
        matchers.extend(given.iter().map(|(name, matcher)| (Arc::clone(name), matcher.clone())));
        Ok(Value::Host(Rc::new(Self { settings: self.settings.clone(), matchers: Rc::new(RefCell::new(matchers)), not: false })))
    }
}

/// `mergeExpects(…)`
pub fn merge(expects: &[Value]) -> Flow<Value> {
    let mut matchers = Fields::default();
    for expect in expects {
        let Some(expect) = expect.as_host::<Expect>() else { return Err(Stop::type_error("mergeExpects() needs expects")) };
        matchers.extend(expect.matchers.borrow().iter().map(|(name, matcher)| (Arc::clone(name), matcher.clone())));
    }
    Ok(Expect::with(Rc::new(RefCell::new(matchers))))
}

impl Host for Expect {
    fn kind(&self) -> &'static str {
        "expect"
    }

    fn type_name(&self) -> &'static str {
        "function"
    }

    fn get(&self, name: &str) -> Option<Value> {
        let not = || Self { settings: self.settings.clone(), matchers: Rc::clone(&self.matchers), not: true };
        (name == "not").then(|| Value::Host(Rc::new(not())))
    }

    fn call(self: Rc<Self>, _: Rc<World>, method: Name, arguments: Vec<Value>) -> Local<Flow<Value>> {
        let first = argument(&arguments, 0);
        let expectation = |mode, settings| {
            let expectation =
                Expectation { received: first.clone(), not: false, mode, settings, matchers: Rc::clone(&self.matchers) };
            Ok(Value::Host(Rc::new(expectation)))
        };
        let settings = self.settings.with(arguments.get(1));
        let outcome = match &*method {
            "" => expectation(Mode::Value, settings),
            "soft" => expectation(Mode::Value, Settings { soft: true, ..settings }),
            "poll" => {
                let intervals = argument(&arguments, 1).field("intervals");
                expectation(Mode::Poll { intervals }, settings)
            }
            "configure" => {
                let settings = self.settings.with(arguments.first());
                Ok(Value::Host(Rc::new(Self { settings, matchers: Rc::clone(&self.matchers), not: false })))
            }
            "extend" => self.extend(&first),
            name => fits(name, self.not, arguments),
        };
        Box::pin(std::future::ready(outcome))
    }
}

#[derive(Clone)]
enum Mode {
    Value,
    /// Asks again until the answer passes.
    Poll {
        intervals: Value,
    },
    Resolves,
    Rejects,
}

#[derive(Clone)]
struct Expectation {
    received: Value,
    not: bool,
    mode: Mode,
    settings: Settings,
    matchers: Matchers,
}

impl Host for Expectation {
    fn kind(&self) -> &'static str {
        "expect()"
    }

    fn get(&self, name: &str) -> Option<Value> {
        let changed = match name {
            "not" => Self { not: !self.not, ..self.clone() },
            "resolves" => Self { mode: Mode::Resolves, ..self.clone() },
            "rejects" => Self { mode: Mode::Rejects, ..self.clone() },
            _ => return None,
        };
        Some(Value::Host(Rc::new(changed)))
    }

    fn call(self: Rc<Self>, world: Rc<World>, method: Name, arguments: Vec<Value>) -> Local<Flow<Value>> {
        Box::pin(async move {
            let outcome = match &self.mode {
                Mode::Poll { intervals } => {
                    let title = || format!("expect.poll().{method}()");
                    record(&world, title, "call", self.poll(&world, &method, &arguments, intervals)).await
                }
                _ => self.check(&world, &method, &arguments).await,
            };
            let stop = match outcome {
                Ok(()) => return Ok(Value::Undefined),
                Err(stop @ Stop::Thrown(_)) => stop,
                Err(other) => return Err(other),
            };
            let stop = match &self.settings.message {
                Some(message) => stop.reword(|error| format!("{message}\n\n{error}")),
                None => stop,
            };
            match world.test().filter(|_| self.settings.soft) {
                Some(test) => {
                    test.soft_errors.borrow_mut().push(stop);
                    Ok(Value::Undefined)
                }
                None => Err(stop),
            }
        })
    }
}

impl Expectation {
    async fn poll(&self, world: &Rc<World>, method: &Name, arguments: &[Value], intervals: &Value) -> Flow<()> {
        let given = pauses(intervals, &[0.0, 20.0, 50.0, 100.0, 100.0, 250.0]);
        let timeout = world.time_left(self.settings.timeout.or_else(|| world.expect_timeout()));
        retry(world, timeout, &given, async || {
            let received = call_and_wait(world, &self.received, Vec::new()).await?;
            let again = Self { received, mode: Mode::Value, ..self.clone() };
            again.check(world, method, arguments).await
        })
        .await
    }

    async fn check(&self, world: &Rc<World>, method: &Name, arguments: &[Value]) -> Flow<()> {
        let is_rejection = matches!(self.mode, Mode::Rejects);
        let received = match (&self.mode, &self.received) {
            (Mode::Resolves | Mode::Rejects, received) => {
                let received = if received.is_function() {
                    Box::pin(call_and_wait(world, received, Vec::new())).await
                } else {
                    Box::pin(finish(world, received.clone())).await
                };
                match (received, is_rejection) {
                    (Ok(value), false) => value,
                    (Err(Stop::Thrown(error)), true) => error,
                    (Ok(value), true) => {
                        return Err(Stop::error(format!("expected a rejection, but it resolved to {}", value.show())));
                    }
                    (Err(stop), _) => return Err(stop),
                }
            }
            (_, received) => received.clone(),
        };
        bridge::read(world, std::slice::from_ref(&received)).await?;
        let matcher = self.matchers.borrow().get(method).cloned();
        if let Some(matcher) = matcher {
            return Box::pin(self.check_own(world, &matcher, received, method, arguments)).await;
        }
        if &**method == "toPass" {
            return Box::pin(self.pass(world, arguments)).await;
        }
        if let "toThrow" | "toThrowError" = &**method {
            let expected = argument(arguments, 0);
            let is_error =
                matches!(&received, Value::Error(_)) || received.as_host::<Remote>().is_some_and(|remote| remote.is_error);
            let thrown = if is_rejection && is_error {
                Some(received)
            } else if received.type_name() != "function" {
                if !matches!(self.mode, Mode::Resolves | Mode::Rejects) {
                    return Err(unfit(method, "a function", &received));
                }
                None
            } else {
                match Box::pin(call_and_wait(world, &received, Vec::new())).await {
                    Err(Stop::Thrown(error)) => Some(error),
                    Err(other) => return Err(other),
                    Ok(_) => None,
                }
            };
            let pass = is_as_asked(thrown.as_ref().unwrap_or(&Value::Undefined), &expected)? && thrown.is_some();
            let shown = thrown.as_ref().map_or_else(|| "no error".into(), Value::to_text);
            return self.judge(pass, method, arguments, &thrown.unwrap_or_default(), &shown);
        }
        if &**method == "toBeOK" {
            let Some(response) = received.as_host::<ApiResponse>() else { return Err(Stop::gap("toBeOK() of this")) };
            let title = || format!("expect(response){}.toBeOK()", if self.not { ".not" } else { "" });
            return record(world, title, "call", async { response.check(self.not) }).await;
        }
        if &**method == "toMatchSnapshot" {
            return snapshots::check_value(world, &received, self.not, arguments);
        }
        if let Some(subject) = received.as_host::<Subject>() {
            let limit = self.settings.timeout.or_else(|| world.expect_timeout());
            return Box::pin(subject.expect(world, method, self.not, arguments, limit)).await;
        }
        let is_page = received.as_host::<Page>().is_some();
        if &**method == "toHaveScreenshot" {
            return Box::pin(self.check_screen(world, &received, arguments)).await;
        }
        if let ("toHaveJSProperty", Some(locator)) = (&**method, received.as_host::<Locator>()) {
            return Box::pin(self.check_property(world, &locator, arguments)).await;
        }
        if let ("toHaveURL", Some(page)) = (&**method, received.as_host::<Page>())
            && argument(arguments, 0).is_function()
        {
            return Box::pin(self.check_address(world, &page, arguments)).await;
        }
        if let Some(asked) = page_check(method, self.not, arguments, received.as_host::<Locator>().is_some(), is_page) {
            let timeout = asked.options.get("timeout").and_then(Value::as_number);
            let timeout = timeout.or(self.settings.timeout).or_else(|| world.expect_timeout());
            let title = || {
                format!(
                    "expect({}){}.{method}()",
                    if is_page { "page".to_owned() } else { received.to_text() },
                    if self.not { ".not" } else { "" }
                )
            };
            let work = async {
                let Err(mismatch) = check(world, &received, asked, timeout).await? else { return Ok(()) };
                let mut lines = vec![format!("{} failed", mismatch.title), String::new()];
                let show = |value: &Value| {
                    let is_hidden = mismatch.is_secret && value.as_text().is_none_or(|text| !text.is_empty());
                    if is_hidden { Value::from(HIDDEN).show() } else { value.show() }
                };
                if let Some(expected) = &mismatch.expected {
                    lines.push(format!("Expected: {}{}", if self.not { "not " } else { "" }, show(expected)));
                }
                lines.push(format!("Received: {}", show(&mismatch.received)));
                let limit = timeout.unwrap_or(0.0);
                #[expect(clippy::cast_precision_loss, reason = "milliseconds of a test")]
                let is_cut = (world.time_left(Some(limit)) as f64) < limit;
                lines.push(format!("Timeout:  {}", if is_cut { "end of test".to_owned() } else { format!("{limit}ms") }));
                let told = [
                    ("name", (&**method).into()),
                    ("pass", self.not.into()),
                    ("expected", mismatch.expected.unwrap_or_default()),
                    ("actual", mismatch.received),
                    ("timeout", limit.into()),
                    ("log", Value::list([])),
                ];
                Err(with_result(&lines.join("\n"), named(told)))
            };
            return record(world, title, "call", work).await;
        }
        let is_kind = &**method == "toBeInstanceOf" && matches!(arguments.first(), Some(Value::Class(_)));
        if !is_kind && !matches!(&**method, "toBe" | "toBeDefined" | "toBeUndefined" | "toBeNull" | "toBeTruthy" | "toBeFalsy") {
            for value in [&received].into_iter().chain(arguments) {
                only_local(value, "checking the content")?;
            }
        }
        match passes(method, &received, arguments)? {
            Some(pass) => self.judge(pass, method, arguments, &received, &received.show()),
            None => Err(Stop::gap(format_args!("expect().{method}() of {}", received.show()))),
        }
    }

    /// Asks one of the project's own checks.
    async fn check_own(&self, world: &Rc<World>, matcher: &Value, received: Value, name: &Name, given: &[Value]) -> Flow<()> {
        let title = || format!("expect({}){}.{name}()", received.show(), if self.not { ".not" } else { "" });
        let promise = match self.mode {
            Mode::Resolves => "resolves",
            Mode::Rejects => "rejects",
            _ => "",
        };
        let timeout = self.settings.timeout.or_else(|| world.expect_timeout());
        let this = Value::object(named([
            ("isNot", self.not.into()),
            ("promise", promise.into()),
            ("timeout", timeout.unwrap_or(0.0).into()),
            ("equals", Value::pure("equals", |values| Ok(equals(&argument(values, 0), &argument(values, 1), false).into()))),
            ("utils", utilities()),
        ]));
        let arguments = [received.clone()].into_iter().chain(given.iter().cloned()).collect();
        let work = async {
            let result = wait(call(world, matcher, Some(this), arguments).await?).await?;
            let Value::Bool(pass) = result.field("pass") else {
                let message = format!("Unexpected return from a matcher function: {name}() has to answer {{ message, pass }}");
                return Err(Stop::error(message));
            };
            if pass != self.not {
                return Ok(());
            }
            let message = result.field("message");
            let message = if message.is_function() { call_and_wait(world, &message, Vec::new()).await? } else { message };
            let mut told = if let Value::Object(object) = &result { object.fields.borrow().clone() } else { Fields::default() };
            told.insert("name".into(), Value::Text(Arc::clone(name)));
            Err(with_result(&message.to_text(), told))
        };
        record(world, title, "call", work).await
    }

    /// Waits until the page is at an address that a function of the test accepts.
    async fn check_address(&self, world: &Rc<World>, page: &Page, arguments: &[Value]) -> Flow<()> {
        let title = format!("expect(page){}.toHaveURL()", if self.not { ".not" } else { "" });
        let timeout = argument(arguments, 1).field("timeout").as_number().or(self.settings.timeout);
        let timeout = timeout.or_else(|| world.expect_timeout());
        let accepts = argument(arguments, 0);
        let pauses = pauses(&Value::Undefined, &[0.0, 20.0, 50.0, 100.0]);
        let work = retry(world, world.time_left(timeout), &pauses, async || {
            let url = page.url();
            if super::network::is_meant(world, &accepts, &url).await? != self.not {
                return Ok(());
            }
            let not = if self.not { "not " } else { "" };
            let shown = [accepts.show(), Value::from(url.as_str()).show()];
            Err(Stop::error(format!("{title} failed\n\nExpected: {not}{}\nReceived: {}", shown[0], shown[1])))
        });
        record(world, || title.clone(), "call", work).await
    }

    async fn check_property(&self, world: &Rc<World>, locator: &Locator, arguments: &[Value]) -> Flow<()> {
        const READ: &str = "(element, path) => path.split('.').reduce((value, name) => value?.[name], element)";
        let title = format!("expect({}){}.toHaveJSProperty()", locator.title, if self.not { ".not" } else { "" });
        let timeout = argument(arguments, 2).field("timeout").as_number().or(self.settings.timeout);
        let timeout = timeout.or_else(|| world.expect_timeout());
        let (name, expected) = (argument(arguments, 0), argument(arguments, 1));
        let pauses = pauses(&Value::Undefined, &[0.0, 20.0, 50.0, 100.0, 100.0, 250.0]);
        let work = retry(world, world.time_left(timeout), &pauses, async || {
            let left = Some(timeout.unwrap_or(0.0));
            let received = locator.run_script(world, READ, name.clone(), left).await?;
            if equals(&received, &expected, false) != self.not {
                return Ok(());
            }
            let not = if self.not { "not " } else { "" };
            let lines = [format!("{title} failed\n"), format!("Expected: {not}{}", expected.show())];
            Err(Stop::error(format!("{}\nReceived: {}", lines.join("\n"), received.show())))
        });
        record(world, || title.clone(), "call", work).await
    }

    async fn check_screen(&self, world: &Rc<World>, received: &Value, arguments: &[Value]) -> Flow<()> {
        let locator = received.as_host::<Locator>();
        let page = match (&locator, received) {
            (Some(locator), _) => Rc::clone(&locator.page),
            (_, Value::Host(host)) if let Ok(page) = Rc::downcast::<Page>(Rc::clone(host) as Rc<dyn Any>) => page,
            _ => return Err(Stop::type_error("toHaveScreenshot() needs a page or a locator")),
        };
        let shown = locator.as_ref().map_or_else(|| "page".to_owned(), |locator| locator.title.clone());
        let title = format!("expect({shown}){}.toHaveScreenshot()", if self.not { ".not" } else { "" });
        let timeout = self.settings.timeout.or_else(|| world.expect_timeout());
        let work = snapshots::check_screen(world, &title, &page, locator.as_deref(), self.not, timeout, arguments);
        let work = spend(world, phase::ENGINE, None, work);
        record(world, || title.clone(), "call", work).await
    }

    fn judge(&self, pass: bool, method: &str, arguments: &[Value], received: &Value, shown: &str) -> Flow<()> {
        if pass != self.not {
            return Ok(());
        }
        let not = if self.not { ".not" } else { "" };
        let told =
            [("name", method.into()), ("pass", pass.into()), ("expected", argument(arguments, 0)), ("actual", received.clone())];
        let mut lines = vec![
            format!("expect(received){not}.{method}({})", if arguments.is_empty() { "" } else { "expected" }),
            String::new(),
        ];
        let difference = match (received, arguments) {
            (Value::Text(received), [Value::Text(expected)]) if matches!(method, "toBe" | "toEqual" | "toStrictEqual") => {
                let has_lines = received.contains('\n') || expected.contains('\n');
                (has_lines && !self.not).then(|| snapshots::first_difference(received, expected)).flatten()
            }
            _ => None,
        };
        if let Some(difference) = difference {
            lines.push(format!("Expected (-) and received (+)\n{difference}"));
        } else {
            if !arguments.is_empty() {
                let expected = arguments.iter().map(Value::show).collect::<Vec<_>>().join(", ");
                lines.push(format!("Expected: {}{expected}", if self.not { "not " } else { "" }));
            }
            lines.push(match received {
                Value::Text(text) if text.trim_end().contains('\n') => {
                    format!("Received:\n  {}", text.trim_end().replace('\n', "\n  "))
                }
                _ => format!("Received: {shown}"),
            });
        }
        Err(with_result(&lines.join("\n"), named(told)))
    }

    /// Runs the received function until it throws nothing.
    async fn pass(&self, world: &Rc<World>, arguments: &[Value]) -> Flow<()> {
        let given = argument(arguments, 0);
        let timeout = world.time_left(given.field("timeout").as_number().or(self.settings.timeout));
        let pauses = pauses(&given.field("intervals"), &[100.0, 250.0, 500.0, 1000.0]);
        retry(world, timeout, &pauses, async || match (call_and_wait(world, &self.received, Vec::new()).await, self.not) {
            (Ok(_), true) => Err(Stop::error("expected the function to throw, but it passed")),
            (Err(Stop::Thrown(_)), true) => Ok(()),
            (outcome, _) => outcome.map(drop),
        })
        .await
    }
}

fn named<const N: usize>(fields: [(&str, Value); N]) -> Fields {
    fields.into_iter().map(|(name, value)| (Name::from(name), value)).collect()
}

/// An error that says what was compared, for checks of the project that ask others.
fn with_result(message: &str, mut result: Fields) -> Stop {
    let error = builtins::error("Error", message);
    result.insert("message".into(), message.into());
    if let Value::Error(error) = &error {
        error.members.borrow_mut().insert("matcherResult".into(), Value::object(result));
    }
    Stop::Thrown(error)
}

/// The members of [`utilities`].
pub const UTILITIES: &[&str] = &[
    "BOLD_WEIGHT",
    "DIM_COLOR",
    "EXPECTED_COLOR",
    "INVERTED_COLOR",
    "RECEIVED_COLOR",
    "diff",
    "equals",
    "matcherHint",
    "printDiffOrStringify",
    "printExpected",
    "printReceived",
    "stringify",
];

/// `this.utils` of the project's own checks: how others word what they found.
fn utilities() -> Value {
    let show = |name| Value::pure(name, |values: &[Value]| Ok(argument(values, 0).show().as_str().into()));
    let plain = |name| Value::pure(name, |values: &[Value]| Ok(argument(values, 0).to_text().into()));
    let compare = |name| {
        Value::pure(name, |values: &[Value]| {
            let label = |at, usual: &str| argument(values, at).as_text().map_or_else(|| usual.to_owned(), ToString::to_string);
            let (expected, received) = (argument(values, 0).show(), argument(values, 1).show());
            Ok(format!("{}: {expected}\n{}: {received}", label(2, "Expected"), label(3, "Received")).as_str().into())
        })
    };
    let hint = |values: &[Value]| {
        let options = argument(values, 3);
        let text = |value: Value, usual: &str| if value.is_nothing() { usual.to_owned() } else { value.to_text().to_string() };
        let (received, expected) = (text(argument(values, 1), "received"), text(argument(values, 2), "expected"));
        let mut hint = if received.is_empty() { "expect".to_owned() } else { format!("expect({received})") };
        for part in
            [text(options.field("promise"), ""), if options.field("isNot").is_true() { "not".into() } else { String::new() }]
        {
            hint += &if part.is_empty() { part } else { format!(".{part}") };
        }
        let second = text(options.field("secondArgument"), "");
        let second = if second.is_empty() { second } else { format!(", {second}") };
        hint += &format!(".{}({expected}{second})", argument(values, 0).to_text());
        let comment = text(options.field("comment"), "");
        Ok(if comment.is_empty() { hint } else { format!("{hint} // {comment}") }.as_str().into())
    };
    Value::object(named([
        ("BOLD_WEIGHT", plain("BOLD_WEIGHT")),
        ("DIM_COLOR", plain("DIM_COLOR")),
        ("EXPECTED_COLOR", plain("EXPECTED_COLOR")),
        ("INVERTED_COLOR", plain("INVERTED_COLOR")),
        ("RECEIVED_COLOR", plain("RECEIVED_COLOR")),
        ("diff", compare("diff")),
        ("matcherHint", Value::pure("matcherHint", hint)),
        ("printDiffOrStringify", compare("printDiffOrStringify")),
        ("printExpected", show("printExpected")),
        ("printReceived", show("printReceived")),
        ("stringify", show("stringify")),
    ]))
}

fn pauses(given: &Value, usual: &[f64]) -> Vec<Duration> {
    let given = match given {
        Value::List(list) if !list.borrow().is_empty() => list.borrow().iter().map(Value::to_number).collect(),
        _ => usual.to_vec(),
    };
    given.into_iter().map(|pause| Duration::try_from_secs_f64(pause / 1000.0).unwrap_or_default()).collect()
}

/// Tries until it works or `timeout` milliseconds are over, and answers how the last attempt went.
async fn retry(world: &World, timeout: u64, pauses: &[Duration], mut attempt: impl AsyncFnMut() -> Flow<()>) -> Flow<()> {
    let deadline = Instant::now() + Duration::from_millis(timeout);
    let mut pauses_taken = Pauses::new(world);
    for count in 0.. {
        let outcome = attempt().await;
        pauses_taken.came_true = outcome.is_ok();
        let pause = pauses[count.min(pauses.len() - 1)];
        if !matches!(&outcome, Err(stop @ Stop::Thrown(_)) if !stop.is_gap()) || Instant::now() + pause > deadline {
            return outcome;
        }
        pauses_taken.begin(pause);
        sleep(pause).await;
    }
    Ok(())
}

/// What a check of a page or a locator asks for, or nothing if it is one of plain values.
fn page_check(name: &Name, not: bool, arguments: &[Value], is_locator: bool, is_page: bool) -> Option<Check> {
    let options = |at: usize| match arguments.get(at) {
        Some(Value::Object(object)) => object.fields.borrow().clone(),
        _ => Fields::default(),
    };
    let mut check = Check { matcher: Arc::clone(name), not, expected: None, name: None, options: options(0) };
    match &**name {
        "toHaveTitle" | "toHaveURL" | "toMatchAriaSnapshot" if is_page => {}
        _ if !is_locator => return None,
        "toBeAttached" | "toBeChecked" | "toBeEditable" | "toBeEnabled" | "toBeVisible" => {
            // `{ visible: false }` and friends ask for the opposite.
            let state = name.strip_prefix("toBe").unwrap_or_default().to_lowercase();
            let is_inverted = matches!(check.options.get(state.as_str()), Some(Value::Bool(false)));
            check.options.insert("inverted".into(), is_inverted.into());
            return Some(check);
        }
        "toBeDisabled" | "toBeEmpty" | "toBeFocused" | "toBeHidden" | "toBeInViewport" => return Some(check),
        "toHaveAttribute" | "toHaveCSS" => {
            check.name = arguments.first().cloned();
            // Without a value, the attribute only has to be there.
            let is_value = !matches!(arguments.get(1), None | Some(Value::Object(_)));
            check.expected = is_value.then(|| argument(arguments, 1));
            check.options = options(if is_value { 2 } else { 1 });
            return Some(check);
        }
        "toContainText"
        | "toContainClass"
        | "toHaveAccessibleDescription"
        | "toHaveAccessibleErrorMessage"
        | "toHaveAccessibleName"
        | "toHaveClass"
        | "toHaveCount"
        | "toHaveId"
        | "toHaveRole"
        | "toHaveText"
        | "toHaveValue"
        | "toHaveValues"
        | "toMatchAriaSnapshot" => {}
        _ => return None,
    }
    check.expected = Some(argument(arguments, 0));
    check.options = options(1);
    Some(check)
}
