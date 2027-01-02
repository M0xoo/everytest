//! The values tests work with. They behave like the values of JavaScript, which the tests were written for.

use std::{
    any::Any,
    borrow::Cow,
    cell::{Cell, OnceCell, RefCell},
    collections::HashMap,
    fmt::Write,
    ops::Deref,
    path::Path,
    pin::Pin,
    rc::Rc,
    sync::Arc,
};

use everytest_language::{Class, Function, Imported, Name, Position, SYMBOL};
use indexmap::IndexMap;
use serde::de::{DeserializeSeed, Deserializer, MapAccess, SeqAccess, Visitor};
use tokio::sync::Notify;

use super::{
    World,
    bridge::Remote,
    iterators::{self, Symbol},
    modules::Exports,
};

pub type Local<T> = Pin<Box<dyn Future<Output = T>>>;
pub type Fields = IndexMap<Name, Value, foldhash::fast::RandomState>;
pub type Flow<T> = Result<T, Stop>;

#[derive(Clone, Default)]
pub enum Value {
    #[default]
    Undefined,
    Null,
    Bool(bool),
    Number(f64),
    Text(Name),
    Regex(Rc<Regex>),
    /// A function for the page to run, as JavaScript.
    InPage(Name),
    List(Rc<List>),
    Object(Rc<Object>),
    Function(Rc<Closure>),
    Class(Rc<ClassValue>),
    Native(Rc<Native>),
    Error(Rc<Thrown>),
    Promise(Rc<Promise>),
    Host(Rc<dyn Host>),
}

thread_local! {
    /// The gaps the worker of this thread ran into. A test may well catch the error of one.
    static MISSED: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

/// The gaps since this was last asked.
pub fn missed() -> Vec<String> {
    MISSED.take()
}

/// Notes something that is not done here as JavaScript does it, where no error can be given. Node runs the file then.
pub fn miss(what: impl std::fmt::Display) {
    MISSED.with_borrow_mut(|missed| missed.push(format!("{what} is not supported by EveryTest yet")));
}

pub fn has_missed_nothing() -> bool {
    MISSED.with_borrow(Vec::is_empty)
}

/// Why a program does not simply go on with the next statement.
#[derive(Clone)]
pub enum Stop {
    Thrown(Value),
    Return(Value),
    /// Of the loop around it, or of whatever has this label.
    Break(Option<Name>),
    Continue,
    /// A loop took all the turns its function had.
    Long,
    /// An optional chain ended early.
    Nothing,
    /// The test decided not to run.
    Skipped,
}

pub struct Regex {
    pub source: Name,
    pub flags: Name,
    compiled: regress::Regex,
    /// `lastIndex`, which counts only with the flags `g` and `y`.
    pub last: Cell<usize>,
}

impl Regex {
    pub fn new(source: Name, flags: Name) -> Result<Self, String> {
        let mut sorted: Vec<char> = flags.chars().collect();
        sorted.sort_unstable();
        let is_known = |flag: &char| "dgimsuvy".contains(*flag);
        if !sorted.iter().all(is_known)
            || sorted.windows(2).any(|pair| pair[0] == pair[1])
            || flags.contains('u') && flags.contains('v')
        {
            return Err("invalid flags".to_owned());
        }
        let flags = Name::from(sorted.into_iter().collect::<String>());
        // Where to begin is up to whoever uses it.
        let relevant: String = flags.chars().filter(|flag| !matches!(flag, 'g' | 'y' | 'd')).collect();
        let compiled = regress::Regex::with_flags(&source, relevant.as_str()).map_err(|error| error.to_string())?;
        Ok(Self { source, flags, compiled, last: Cell::default() })
    }

    pub fn matches(&self, text: &str) -> bool {
        let is_halved = !self.flags.contains(['u', 'v']) && self.source.is_ascii() && !self.source.contains("\\u");
        self.compiled.find(&if is_halved { halved(text) } else { text.into() }).is_some()
    }

    /// Whether JavaScript finds something else from the byte `from` on, as without a flag for it some characters, such as
    /// most emoji, are two there.
    pub fn is_split(&self, text: &str, from: usize) -> bool {
        if self.flags.contains(['u', 'v']) || matches!(halved(text), Cow::Borrowed(_)) {
            return false;
        }
        if self.flags.contains('y') || !self.source.is_ascii() || self.source.contains("\\u") {
            return true;
        }
        let halves = halved(text);
        let place = |at: usize| halved(&text[..at]).len();
        let mut others = self.compiled.find_from(&halves, place(from));
        for found in self.compiled.find_from(text, from) {
            let Some(other) = others.next() else { return true };
            let ranges = found.groups().map(|group| group.map(|range| place(range.start)..place(range.end)));
            if found.range().is_empty() || !ranges.eq(other.groups()) {
                return true;
            }
        }
        others.next().is_some()
    }

    pub fn is_global(&self) -> bool {
        self.flags.contains('g')
    }

    pub fn compiled(&self) -> &regress::Regex {
        &self.compiled
    }
}

/// `text` with two characters that no pattern knows by name for every one that JavaScript takes for two.
fn halved(text: &str) -> Cow<'_, str> {
    let is_two = |character: char| character.len_utf16() > 1;
    if text.contains(is_two) { text.replace(is_two, "\u{e000}\u{e001}").into() } else { text.into() }
}

/// The items of a list, which is what most of its uses are about.
#[derive(Default)]
pub struct List {
    items: RefCell<Vec<Value>>,
    /// Whatever it has by name, such as the `groups` of a match.
    pub members: RefCell<Fields>,
    /// Whether some of its places were never given anything, which JavaScript tells from `undefined`.
    pub has_gaps: Cell<bool>,
}

impl Deref for List {
    type Target = RefCell<Vec<Value>>;

    fn deref(&self) -> &Self::Target {
        &self.items
    }
}

#[derive(Default)]
pub struct Object {
    pub class: Option<Rc<ClassValue>>,
    pub fields: RefCell<Fields>,
    /// `Path` and `PATH` are the same field, as in the environment on Windows.
    pub ignores_case: bool,
}

impl Object {
    /// Whether it has a method that JavaScript asks for its text or its number.
    fn says_what_it_is(&self) -> bool {
        let is_one = |name: &str| matches!(name, "toString" | "valueOf") || name.starts_with(SYMBOL);
        self.fields.borrow().keys().any(|name| is_one(name)) || self.class.as_ref().is_some_and(|class| class.has_method(&is_one))
    }

    /// Whether it was written with `get` or `set`: those are fields too, unlike the ones of a class.
    pub fn has_accessors(&self) -> bool {
        self.class.as_ref().is_some_and(|class| &*class.class.name == "Object" && !class.class.methods.is_empty())
    }

    /// Its fields as JavaScript lists them: numbers come first, and what is private or has a symbol for a name does not come.
    pub fn shown(&self) -> Vec<(Name, Value)> {
        let is_private = |name: &str| self.class.is_some() && name.starts_with('#');
        let fields = self.fields.borrow();
        let fields = fields.iter().filter(|(name, _)| !name.starts_with(SYMBOL) && !is_private(name));
        let mut fields: Vec<_> = fields.map(|(name, value)| (Arc::clone(name), value.clone())).collect();
        let number = |name: &str| name.parse::<u32>().ok().filter(|number| *number < u32::MAX && number.to_string() == name);
        if fields.iter().any(|(name, _)| name.starts_with(|first: char| first.is_ascii_digit())) {
            fields.sort_by_key(|(name, _)| number(name).unwrap_or(u32::MAX));
        }
        fields
    }

    /// Whether it has the member `name`, itself or from its class.
    pub fn has(&self, name: &str) -> bool {
        self.fields.borrow().contains_key(name)
            || self.class.as_ref().is_some_and(|class| class.has_method(&|known| known == name))
    }

    /// What the field `name` is called here.
    pub fn key(&self, name: Name) -> Name {
        if !self.ignores_case {
            return name;
        }
        self.fields.borrow().keys().find(|known| known.eq_ignore_ascii_case(&name)).cloned().unwrap_or(name)
    }

    pub fn get(&self, name: &str) -> Option<Value> {
        let fields = self.fields.borrow();
        if self.ignores_case {
            return fields.iter().find(|(known, _)| known.eq_ignore_ascii_case(name)).map(|(_, value)| value.clone());
        }
        fields.get(name).cloned()
    }
}

pub struct Closure {
    pub function: Arc<Function>,
    pub scope: Rc<Scope>,
    /// The class it is a method of, if it was taken from an object.
    pub class: Option<Rc<ClassValue>>,
}

/// What decorators made of the parts of a class that belong to its objects.
#[derive(Default)]
pub struct Decorated {
    pub methods: RefCell<Fields>,
    /// Change what a field starts with.
    pub fields: RefCell<HashMap<Name, Vec<Value>>>,
    /// Called for every new object.
    pub initializers: RefCell<Vec<Value>>,
}

pub struct ClassValue {
    pub class: Arc<Class>,
    pub parent: Option<Rc<ClassValue>>,
    /// The kind of error it extends, itself or through its parents.
    pub error: Option<&'static str>,
    pub scope: Rc<Scope>,
    pub statics: Rc<Object>,
    pub decorated: Decorated,
    /// The same class in Node, if it extends one from there.
    pub in_node: OnceCell<Rc<Remote>>,
}

type Body = dyn Fn(Rc<World>, Vec<Value>) -> Local<Flow<Value>>;

impl ClassValue {
    fn has_method(&self, is_one: &impl Fn(&str) -> bool) -> bool {
        self.class.methods.iter().any(|method| !method.is_static && is_one(&method.name))
            || self.parent.as_ref().is_some_and(|parent| parent.has_method(is_one))
    }
}

pub struct Native {
    pub name: &'static str,
    pub body: Box<Body>,
    pub members: Fields,
}

/// An error, with where the test's own code caused it.
#[derive(Clone)]
pub struct Thrown {
    pub name: Name,
    pub message: String,
    pub at: Option<Place>,
    /// Something that works elsewhere but not here.
    pub is_gap: bool,
    /// Whatever else it says, such as `matcherResult`.
    pub members: RefCell<Fields>,
    /// What a class of the test made it of.
    pub object: Option<Rc<Object>>,
}

#[derive(Clone)]
pub struct Place {
    pub file: Rc<Path>,
    pub position: Position,
}

/// The result of something that goes on at the same time.
#[derive(Default)]
pub struct Promise {
    pub outcome: RefCell<Option<Result<Value, Stop>>>,
    pub settled: Notify,
    /// Whether anyone will hear how it ends.
    pub is_awaited: Cell<bool>,
}

/// Something the engine provides, such as a page.
pub trait Host: Any {
    fn kind(&self) -> &'static str;

    /// What reading a member gives, if it is more than a function to call.
    fn get(&self, _name: &str) -> Option<Value> {
        None
    }

    /// Calls a member, or the thing itself if `method` is empty.
    fn call(self: Rc<Self>, world: Rc<World>, method: Name, arguments: Vec<Value>) -> Local<Flow<Value>>;

    fn describe(&self) -> String {
        self.kind().to_owned()
    }

    /// Whether what a method answers can take a while, so that a test has to wait for it.
    fn takes_time(&self, _: &str) -> bool {
        true
    }

    /// What `JSON.stringify` makes of it, if anything.
    fn to_json(&self) -> Option<serde_json::Value> {
        None
    }

    /// The values that its JSON is made of.
    fn parts(&self) -> &[Value] {
        &[]
    }

    /// What `typeof` says.
    fn type_name(&self) -> &'static str {
        "object"
    }

    fn is_true(&self) -> bool {
        true
    }

    /// How a report shows it.
    fn show(&self) -> String {
        self.describe()
    }

    /// Whether `other` has the same content, for things that are compared by it.
    fn is_equal(&self, _other: &Value) -> bool {
        false
    }
}

/// Variables by name, in the block they belong to and those around it.
pub struct Scope {
    file: Rc<Path>,
    names: RefCell<HashMap<Name, Value>>,
    /// Names that stand for what other files export, in the scope of a file.
    imports: RefCell<HashMap<Name, (Rc<Exports>, Imported)>>,
    parent: Option<Rc<Scope>>,
    /// How many turns loops may still take in here, if that is limited.
    turns: OnceCell<Rc<Cell<u32>>>,
}

impl Scope {
    pub fn of_file(file: Rc<Path>, parent: Option<Rc<Scope>>) -> Rc<Self> {
        Rc::new(Self { file, names: RefCell::default(), imports: RefCell::default(), parent, turns: OnceCell::new() })
    }

    pub fn inside(parent: &Rc<Scope>) -> Rc<Self> {
        Rc::new(Self {
            file: Rc::clone(&parent.file),
            names: RefCell::default(),
            imports: RefCell::default(),
            parent: Some(Rc::clone(parent)),
            turns: parent.turns.clone(),
        })
    }

    /// The scope of the next turn of a loop: closures made in this one keep its variables as they are now.
    pub fn next_turn(&self) -> Rc<Self> {
        Rc::new(Self {
            file: Rc::clone(&self.file),
            names: self.names.clone(),
            imports: RefCell::default(),
            parent: self.parent.clone(),
            turns: self.turns.clone(),
        })
    }

    pub fn limit_turns(&self, turns: u32) {
        let _ = self.turns.set(Rc::new(Cell::new(turns)));
    }

    /// Counts a turn of a loop, and answers whether it may go on.
    pub fn take_turn(&self) -> bool {
        let Some(turns) = self.turns.get() else { return true };
        let left = turns.get();
        turns.set(left.saturating_sub(1));
        left > 0
    }

    pub fn file(&self) -> &Path {
        &self.file
    }

    pub fn place(&self, position: Position) -> Place {
        Place { file: Rc::clone(&self.file), position }
    }

    pub fn declare(&self, name: &Name, value: Value) {
        self.names.borrow_mut().insert(Arc::clone(name), value);
    }

    pub fn import(&self, name: &Name, exports: Rc<Exports>, what: Imported) {
        self.imports.borrow_mut().insert(Arc::clone(name), (exports, what));
    }

    pub fn get(&self, name: &str) -> Option<Value> {
        let mut scope = Some(self);
        while let Some(here) = scope {
            if let Some(value) = here.names.borrow().get(name) {
                return Some(value.clone());
            }
            if let Some((exports, what)) = here.imports.borrow().get(name) {
                return Some(exports.get(what).unwrap_or_default());
            }
            scope = here.parent.as_deref();
        }
        None
    }

    /// Answers whether there is such a variable.
    pub fn assign(&self, name: &str, value: Value) -> bool {
        let mut scope = Some(self);
        while let Some(here) = scope {
            if let Some(known) = here.names.borrow_mut().get_mut(name) {
                *known = value;
                return true;
            }
            scope = here.parent.as_deref();
        }
        false
    }
}

/// Reads JSON into values. It knows the names of fields it met, as those of a list have the same ones.
struct Reading<'n>(&'n mut Vec<Name>);

impl Reading<'_> {
    fn name(&mut self, name: &str) -> Name {
        /// More are looked through more slowly than they are made.
        const MOST: usize = 16;
        if let Some(known) = self.0.iter().find(|known| ***known == *name) {
            return Arc::clone(known);
        }
        let name = Name::from(name);
        if self.0.len() < MOST {
            self.0.push(Arc::clone(&name));
        }
        name
    }
}

impl<'de> DeserializeSeed<'de> for Reading<'_> {
    type Value = Value;

    fn deserialize<D: Deserializer<'de>>(self, reader: D) -> Result<Value, D::Error> {
        reader.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for Reading<'_> {
    type Value = Value;

    fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
        formatter.write_str("any valid JSON value")
    }

    fn visit_unit<E>(self) -> Result<Value, E> {
        Ok(Value::Null)
    }

    fn visit_bool<E>(self, value: bool) -> Result<Value, E> {
        Ok(value.into())
    }

    #[expect(clippy::cast_precision_loss, reason = "numbers are what JavaScript has for counting")]
    fn visit_i64<E>(self, value: i64) -> Result<Value, E> {
        Ok(Value::Number(value as f64))
    }

    #[expect(clippy::cast_precision_loss, reason = "numbers are what JavaScript has for counting")]
    fn visit_u64<E>(self, value: u64) -> Result<Value, E> {
        Ok(Value::Number(value as f64))
    }

    fn visit_f64<E>(self, value: f64) -> Result<Value, E> {
        Ok(value.into())
    }

    fn visit_str<E>(self, value: &str) -> Result<Value, E> {
        Ok(value.into())
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut items: A) -> Result<Value, A::Error> {
        let mut list = Vec::new();
        while let Some(item) = items.next_element_seed(Reading(self.0))? {
            list.push(item);
        }
        Ok(Value::list(list))
    }

    fn visit_map<A: MapAccess<'de>>(mut self, mut entries: A) -> Result<Value, A::Error> {
        let mut fields = Fields::default();
        while let Some(name) = entries.next_key::<std::borrow::Cow<str>>()? {
            let name = self.name(&name);
            fields.insert(name, entries.next_value_seed(Reading(self.0))?);
        }
        Ok(Value::object(fields))
    }
}

impl From<bool> for Value {
    fn from(value: bool) -> Self {
        Self::Bool(value)
    }
}
impl From<f64> for Value {
    fn from(value: f64) -> Self {
        Self::Number(value)
    }
}
impl From<usize> for Value {
    #[expect(clippy::cast_precision_loss, reason = "numbers are what JavaScript has for counting")]
    fn from(value: usize) -> Self {
        Self::Number(value as f64)
    }
}
impl From<&str> for Value {
    fn from(value: &str) -> Self {
        Self::Text(value.into())
    }
}
impl From<String> for Value {
    fn from(value: String) -> Self {
        Self::Text(value.into())
    }
}

impl Value {
    pub fn list(items: impl IntoIterator<Item = Value>) -> Self {
        Self::List(Rc::new(List { items: RefCell::new(items.into_iter().collect()), ..List::default() }))
    }

    pub fn object(fields: Fields) -> Self {
        Self::Object(Rc::new(Object { fields: RefCell::new(fields), ..Object::default() }))
    }

    pub fn native<F>(name: &'static str, body: impl Fn(Rc<World>, Vec<Value>) -> F + 'static) -> Self
    where
        F: Future<Output = Flow<Value>> + 'static,
    {
        Self::Native(Rc::new(Native {
            name,
            body: Box::new(move |world, arguments| Box::pin(body(world, arguments))),
            members: Fields::default(),
        }))
    }

    /// A native function that needs nothing but its arguments.
    pub fn pure(name: &'static str, body: impl Fn(&[Value]) -> Flow<Value> + 'static) -> Self {
        Self::native(name, move |_, arguments| std::future::ready(body(&arguments)))
    }

    /// Reads JSON as it was sent or written.
    pub fn parse(json: &[u8]) -> Flow<Self> {
        Self::read(json).map_err(|error| Stop::named("SyntaxError", format!("invalid JSON: {error}")))
    }

    pub fn read(json: &[u8]) -> serde_json::Result<Self> {
        let mut reader = serde_json::Deserializer::from_slice(json);
        let value = Reading(&mut Vec::new()).deserialize(&mut reader)?;
        reader.end().map(|()| value)
    }

    pub fn from_json(json: &serde_json::Value) -> Self {
        match json {
            serde_json::Value::Null => Self::Null,
            serde_json::Value::Bool(value) => Self::Bool(*value),
            serde_json::Value::Number(value) => Self::Number(value.as_f64().unwrap_or(f64::NAN)),
            serde_json::Value::String(value) => value.as_str().into(),
            serde_json::Value::Array(items) => Self::list(items.iter().map(Self::from_json)),
            serde_json::Value::Object(fields) => {
                Self::object(fields.iter().map(|(name, value)| (Name::from(name.as_str()), Self::from_json(value))).collect())
            }
        }
    }

    /// `None` for what JSON has no place for. A regular expression becomes `{ regex, flags }`.
    pub fn to_json(&self) -> Option<serde_json::Value> {
        Some(match self {
            Self::Null => serde_json::Value::Null,
            Self::Bool(value) => (*value).into(),
            Self::Number(value) => number_to_json(*value),
            Self::Text(value) => (&**value).into(),
            Self::Regex(regex) => serde_json::json!({ "regex": &*regex.source, "flags": &*regex.flags }),
            Self::List(items) => {
                items.borrow().iter().map(|item| item.to_json().unwrap_or(serde_json::Value::Null)).collect::<Vec<_>>().into()
            }
            Self::Object(object) => {
                let fields = object.shown().into_iter();
                serde_json::Value::Object(fields.filter_map(|(name, value)| Some((name.to_string(), value.to_json()?))).collect())
            }
            Self::Error(_) => serde_json::json!({}),
            Self::Undefined | Self::Function(_) | Self::InPage(_) | Self::Class(_) | Self::Native(_) | Self::Promise(_) => {
                return None;
            }
            Self::Host(host) => return host.to_json(),
        })
    }

    /// What JSON has no place for, with where it is in this, such as `items[0].name`.
    pub fn without_json(&self, place: &str, found: &mut Vec<(String, String)>) {
        match self {
            Self::List(items) => {
                for (i, item) in items.borrow().iter().enumerate() {
                    item.without_json(&format!("{place}[{i}]"), found);
                }
            }
            Self::Object(object) => {
                for (name, value) in object.shown() {
                    let place = if place.is_empty() { name.to_string() } else { format!("{place}.{name}") };
                    value.without_json(&place, found);
                }
            }
            Self::Number(number) if number.is_finite() => {}
            Self::Number(_) => found.push((place.to_owned(), self.show())),
            _ if self.to_json().is_none() => found.push((place.to_owned(), self.show())),
            Self::Host(host) => host.parts().iter().for_each(|part| part.without_json(place, found)),
            _ => {}
        }
    }

    pub fn is_nothing(&self) -> bool {
        matches!(self, Self::Undefined | Self::Null)
    }

    pub fn is_function(&self) -> bool {
        matches!(self, Self::Function(_) | Self::Native(_))
    }

    pub fn as_text(&self) -> Option<&Name> {
        if let Self::Text(text) = self { Some(text) } else { None }
    }

    pub fn as_number(&self) -> Option<f64> {
        if let Self::Number(number) = self { Some(*number) } else { None }
    }

    pub fn as_host<T: Host>(&self) -> Option<Rc<T>> {
        let Self::Host(host) = self else { return None };
        let any: Rc<dyn Any> = Rc::clone(host) as Rc<dyn Any>;
        any.downcast().ok()
    }

    /// Where it is, if it is a list, an object or something the engine made, and how many hold it.
    pub fn whereabouts(&self) -> Option<(*const (), usize)> {
        match self {
            Self::List(list) => Some((Rc::as_ptr(list).cast(), Rc::strong_count(list))),
            Self::Object(object) => Some((Rc::as_ptr(object).cast(), Rc::strong_count(object))),
            Self::Host(host) => Some((Rc::as_ptr(host).cast(), Rc::strong_count(host))),
            _ => None,
        }
    }

    /// A field of an object, or undefined.
    pub fn field(&self, name: &str) -> Value {
        match self {
            Self::Object(object) => object.get(name).unwrap_or_default(),
            _ => Self::Undefined,
        }
    }

    pub fn is_true(&self) -> bool {
        match self {
            Self::Undefined | Self::Null => false,
            Self::Bool(value) => *value,
            Self::Number(value) => *value != 0.0 && !value.is_nan(),
            Self::Text(value) => !value.is_empty(),
            Self::Host(host) => host.is_true(),
            _ => true,
        }
    }

    pub fn to_number(&self) -> f64 {
        match self {
            Self::Null => 0.0,
            Self::Bool(value) => f64::from(*value),
            Self::Number(value) => *value,
            Self::Text(text) => text_to_number(text),
            Self::Undefined => f64::NAN,
            other => text_to_number(&other.to_text()),
        }
    }

    /// Its text where nothing depends on it, such as in the title of a step.
    pub fn label(&self) -> String {
        let count = MISSED.with_borrow(Vec::len);
        let text = self.to_text();
        MISSED.with_borrow_mut(|missed| missed.truncate(count));
        text
    }

    /// What it is inside a template or next to a `+`.
    pub fn to_text(&self) -> String {
        match self {
            Self::Undefined => "undefined".to_owned(),
            Self::Null => "null".to_owned(),
            Self::Bool(value) => value.to_string(),
            Self::Number(value) => number_to_text(*value),
            Self::Text(value) => value.to_string(),
            Self::Regex(regex) => format!("/{}/{}", regex.source, regex.flags),
            Self::List(items) => {
                let items = items.borrow();
                let texts = items.iter().map(|item| if item.is_nothing() { String::new() } else { item.to_text() });
                deeper(|| texts.collect::<Vec<_>>().join(","))
            }
            Self::Error(error) if error.message.is_empty() => error.name.to_string(),
            Self::Error(error) if error.name.is_empty() => error.message.clone(),
            Self::Error(error) => format!("{}: {}", error.name, error.message),
            Self::Host(host) => {
                if host.type_name() == "symbol" {
                    miss("the text of a symbol");
                }
                host.describe()
            }
            Self::Object(object) => {
                if object.says_what_it_is() {
                    miss("the text of an object with a method for it");
                }
                "[object Object]".to_owned()
            }
            Self::Promise(_) => "[object Promise]".to_owned(),
            Self::Function(_) | Self::Native(_) | Self::Class(_) | Self::InPage(_) => {
                miss("the text of a function");
                "function".to_owned()
            }
        }
    }

    /// The name of a member that this stands for.
    pub fn to_key(&self) -> Name {
        match self {
            Self::Text(text) => Arc::clone(text),
            Self::Host(_) if let Some(symbol) = self.as_host::<Symbol>() => Arc::clone(symbol.key()),
            _ => self.to_text().into(),
        }
    }

    pub fn type_name(&self) -> &'static str {
        match self {
            Self::Undefined => "undefined",
            Self::Bool(_) => "boolean",
            Self::Number(_) => "number",
            Self::Text(_) => "string",
            Self::Native(native) if matches!(native.name, "JSON" | "Math" | "console") => "object",
            Self::Function(_) | Self::Native(_) | Self::Class(_) | Self::InPage(_) => "function",
            Self::Host(_) if self.as_host::<Remote>().is_some_and(|remote| remote.is_callable) => "function",
            Self::Host(host) => host.type_name(),
            _ => "object",
        }
    }

    /// `===`
    pub fn is_same(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Number(a), Self::Number(b)) => a == b,
            _ => self.is_identical(other),
        }
    }

    /// `Object.is`, for which NaN is itself.
    pub fn is_identical(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Undefined, Self::Undefined) | (Self::Null, Self::Null) => true,
            (Self::Bool(a), Self::Bool(b)) => a == b,
            (Self::Number(a), Self::Number(b)) => a.to_bits() == b.to_bits() || (a.is_nan() && b.is_nan()),
            (Self::Text(a), Self::Text(b)) => a == b,
            (Self::Regex(a), Self::Regex(b)) => Rc::ptr_eq(a, b),
            (Self::List(a), Self::List(b)) => Rc::ptr_eq(a, b),
            (Self::Object(a), Self::Object(b)) => Rc::ptr_eq(a, b),
            (Self::Function(a), Self::Function(b)) => {
                Rc::ptr_eq(a, b) || a.class.is_some() && Arc::ptr_eq(&a.function, &b.function) && Rc::ptr_eq(&a.scope, &b.scope)
            }
            (Self::Class(a), Self::Class(b)) => Rc::ptr_eq(a, b),
            (Self::Native(a), Self::Native(b)) => Rc::ptr_eq(a, b),
            (Self::Error(a), Self::Error(b)) => Rc::ptr_eq(a, b),
            (Self::Promise(a), Self::Promise(b)) => Rc::ptr_eq(a, b),
            (Self::Host(a), Self::Host(b)) => {
                std::ptr::addr_eq(Rc::as_ptr(a), Rc::as_ptr(b)) || a.type_name() == "bigint" && a.is_equal(other)
            }
            _ => false,
        }
    }

    /// `==`
    pub fn is_loosely_same(&self, other: &Self) -> bool {
        let is_plain = |value: &Self| matches!(value.type_name(), "number" | "boolean" | "string" | "bigint" | "symbol");
        match (self, other) {
            _ if self.is_nothing() || other.is_nothing() => self.is_nothing() && other.is_nothing(),
            (Self::Number(_) | Self::Bool(_) | Self::Text(_), Self::Number(_) | Self::Bool(_) | Self::Text(_))
                if self.type_name() != other.type_name() =>
            {
                self.to_number() == other.to_number()
            }
            _ if is_plain(self) != is_plain(other) => {
                miss("`==` between an object and a value that is none");
                false
            }
            _ => self.is_same(other),
        }
    }

    /// How a report shows it.
    pub fn show(&self) -> String {
        let mut out = String::new();
        self.write(&mut out, 0);
        out
    }

    fn write(&self, out: &mut String, depth: usize) {
        const DEEPEST: usize = 6;
        match self {
            Self::Text(text) => write_quoted(out, text),
            Self::List(items) => {
                let items = items.borrow();
                if items.is_empty() {
                    out.push_str("[]");
                } else if depth > DEEPEST {
                    out.push_str("[Array]");
                } else {
                    out.push_str("[ ");
                    for (index, item) in items.iter().enumerate() {
                        if index > 0 {
                            out.push_str(", ");
                        }
                        item.write(out, depth + 1);
                    }
                    out.push_str(" ]");
                }
            }
            Self::Object(object) => {
                let fields = object.fields.borrow();
                if let Some(class) = &object.class {
                    let _ = write!(out, "{} ", class.class.name);
                }
                if fields.is_empty() {
                    out.push_str("{}");
                } else if depth > DEEPEST {
                    out.push_str("[Object]");
                } else {
                    out.push_str("{ ");
                    for (index, (name, value)) in fields.iter().enumerate() {
                        if index > 0 {
                            out.push_str(", ");
                        }
                        if let Some(symbol) = iterators::shown(name) {
                            out.push_str(&symbol);
                        } else if is_plain_name(name) {
                            out.push_str(name)
                        } else {
                            write_quoted(out, name)
                        }
                        out.push_str(": ");
                        value.write(out, depth + 1);
                    }
                    out.push_str(" }");
                }
            }
            Self::Function(_) | Self::Native(_) | Self::InPage(_) => out.push_str("[Function]"),
            Self::Class(class) => {
                let _ = write!(out, "[class {}]", class.class.name);
            }
            Self::Promise(_) => out.push_str("Promise"),
            Self::Host(host) => out.push_str(&host.show()),
            _ => out.push_str(&self.to_text()),
        }
    }
}

fn is_plain_name(name: &str) -> bool {
    !name.starts_with(|first: char| first.is_ascii_digit())
        && !name.is_empty()
        && name.chars().all(|character| character.is_alphanumeric() || character == '_' || character == '$')
}

fn write_quoted(out: &mut String, text: &str) {
    let quote = if text.contains('\'') && !text.contains('"') { '"' } else { '\'' };
    out.push(quote);
    for character in text.chars() {
        match character {
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\\' => out.push_str("\\\\"),
            _ if character == quote => {
                out.push('\\');
                out.push(character);
            }
            _ => out.push(character),
        }
    }
    out.push(quote);
}

/// Whole numbers stay whole, as plugins expect them where they count something.
#[expect(clippy::cast_possible_truncation, reason = "checked to be whole and in range")]
fn number_to_json(value: f64) -> serde_json::Value {
    const LARGEST: f64 = 9_007_199_254_740_991.0;
    if value.fract() == 0.0 && value.abs() <= LARGEST { (value as i64).into() } else { value.into() }
}

/// Lists may hold themselves.
fn deeper(work: impl FnOnce() -> String) -> String {
    const DEEPEST: usize = 100;
    thread_local!(static DEPTH: Cell<usize> = const { Cell::new(0) });
    if DEPTH.get() == DEEPEST {
        miss("the text of a list this deep");
        return String::new();
    }
    DEPTH.set(DEPTH.get() + 1);
    let text = work();
    DEPTH.set(DEPTH.get() - 1);
    text
}

/// What JavaScript takes for space at the ends of a text.
pub fn is_space(character: char) -> bool {
    character == '\u{feff}' || character != '\u{85}' && character.is_whitespace()
}

/// `Number(text)`
#[expect(clippy::cast_precision_loss, reason = "checked to fit")]
fn text_to_number(text: &str) -> f64 {
    let text = text.trim_matches(is_space);
    for (radix, starts) in [(16, ["0x", "0X"]), (8, ["0o", "0O"]), (2, ["0b", "0B"])] {
        if let Some(digits) = starts.iter().find_map(|start| text.strip_prefix(start)) {
            let is_whole = !digits.is_empty() && digits.chars().all(|digit| digit.is_digit(radix));
            return if !is_whole {
                f64::NAN
            } else if let Ok(number) = u64::from_str_radix(digits, radix)
                && number < 1 << 53
            {
                number as f64
            } else {
                miss("a number this long in another base");
                f64::NAN
            };
        }
    }
    match text {
        "" => 0.0,
        "Infinity" | "+Infinity" => f64::INFINITY,
        "-Infinity" => f64::NEG_INFINITY,
        _ if text.contains(|character: char| !matches!(character, '0'..='9' | '+' | '-' | '.' | 'e' | 'E')) => f64::NAN,
        _ => text.parse().unwrap_or(f64::NAN),
    }
}

pub fn number_to_text(value: f64) -> String {
    if value.is_infinite() {
        return if value > 0.0 { "Infinity".to_owned() } else { "-Infinity".to_owned() };
    }
    if value == 0.0 {
        return "0".to_owned();
    }
    let size = value.abs();
    if (1e-6..1e21).contains(&size) || value.is_nan() {
        return value.to_string();
    }
    let text = format!("{value:e}");
    if size >= 1.0 { text.replace('e', "e+") } else { text }
}

impl Stop {
    pub fn error(message: impl Into<String>) -> Self {
        Self::named("Error", message)
    }

    pub fn named(name: &str, message: impl Into<String>) -> Self {
        Self::Thrown(Value::Error(Rc::new(Thrown {
            name: name.into(),
            message: message.into(),
            at: None,
            is_gap: false,
            object: None,
            members: RefCell::default(),
        })))
    }

    pub fn type_error(message: impl Into<String>) -> Self {
        Self::named("TypeError", message)
    }

    /// Something a test may expect that is not built yet.
    pub fn gap(what: impl std::fmt::Display) -> Self {
        let message = format!("{what} is not supported by EveryTest yet");
        MISSED.with_borrow_mut(|missed| missed.push(message.clone()));
        Self::Thrown(Value::Error(Rc::new(Thrown {
            name: "Error".into(),
            message,
            at: None,
            is_gap: true,
            object: None,
            members: RefCell::default(),
        })))
    }

    pub fn is_gap(&self) -> bool {
        matches!(self, Self::Thrown(Value::Error(error)) if error.is_gap)
    }

    /// A method that one of our own values should perhaps have.
    pub fn missing(method: &str) -> Self {
        Self::gap(format_args!("{method}() on this value"))
    }

    /// Fills in where it happened, unless something further in already did.
    pub fn at(self, place: impl FnOnce() -> Place) -> Self {
        match self {
            Self::Thrown(Value::Error(error)) if error.at.as_ref().is_none_or(|at| super::modules::is_built_in(&at.file)) => {
                Self::Thrown(Value::Error(Rc::new(Thrown { at: Some(place()), ..(*error).clone() })))
            }
            other => other,
        }
    }

    /// Changes what the error says.
    pub fn reword(self, change: impl FnOnce(&str) -> String) -> Self {
        match self {
            Self::Thrown(Value::Error(error)) => {
                Self::Thrown(Value::Error(Rc::new(Thrown { message: change(&error.message), ..(*error).clone() })))
            }
            other => other,
        }
    }

    pub fn message(&self) -> String {
        match self {
            Self::Thrown(Value::Error(error)) => error.message.clone(),
            Self::Thrown(value) => format!("thrown: {}", value.show()),
            _ => String::new(),
        }
    }
}

impl Promise {
    pub fn settle(&self, outcome: Flow<Value>) {
        self.outcome.borrow_mut().get_or_insert(outcome);
        self.settled.notify_waiters();
    }

    pub async fn wait(&self) -> Flow<Value> {
        self.is_awaited.set(true);
        loop {
            let settled = self.settled.notified();
            if let Some(outcome) = &*self.outcome.borrow() {
                return outcome.clone();
            }
            settled.await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_is_read_as_serde_reads_it() {
        let nested = format!("{}1{}", "[".repeat(100), "]".repeat(100));
        let too_deep = "[".repeat(200);
        let documents = [
            r#"{"b": [1, -0.0, 2.5e3, 18446744073709551615, 123456789012345678901234567890], "a": null, "b\u00e9\n": "\ud83d\ude00"}"#,
            r#"[{"id": 1, "id": 2, "x": true}, {"x": false, "id": {}}, []]"#,
            " \"text\" ",
            "null",
            &nested,
            // What is no JSON is refused with the same words.
            "",
            "[1,]",
            "{\"a\": 1} x",
            "{1: 2}",
            "\"\\ud800\"",
            "1e999",
            "[1",
            &too_deep,
        ];
        for json in documents {
            let ours = Value::parse(json.as_bytes()).map(|value| value.to_json().unwrap().to_string());
            let known = serde_json::from_str::<serde_json::Value>(json);
            let known = known.map(|value| Value::from_json(&value).to_json().unwrap().to_string());
            assert_eq!(ours.map_err(|stop| stop.message()), known.map_err(|error| format!("invalid JSON: {error}")), "{json}");
        }
    }

    #[test]
    fn many_names_of_fields_are_all_kept() {
        let fields: Vec<_> = (0..40).map(|i| format!("\"field {i}\":{i}")).collect();
        let json = format!("{{{}}}", fields.join(","));
        assert_eq!(Value::parse(json.as_bytes()).unwrap_or_default().to_json().unwrap().to_string(), json);
    }

    #[test]
    fn numbers_read_as_in_javascript() {
        let shown = [1.0, 0.5, -0.0, 1e21, 1e-7, f64::NAN, f64::NEG_INFINITY].map(number_to_text);
        assert_eq!(shown, ["1", "0.5", "0", "1e+21", "1e-7", "NaN", "-Infinity"]);
        assert_eq!(Value::Number(3.0).to_json().unwrap().to_string(), "3");
    }

    #[test]
    fn the_environment_on_windows_ignores_case() {
        let environment = Object { ignores_case: true, ..Object::default() };
        environment.fields.borrow_mut().insert("SYSTEMROOT".into(), "C:\\Windows".into());
        assert_eq!(environment.get("SystemRoot").unwrap().show(), environment.get("SYSTEMROOT").unwrap().show());
        assert_eq!(&*environment.key("SystemRoot".into()), "SYSTEMROOT");
        assert_eq!(&*environment.key("Other".into()), "Other");
        assert!(environment.get("Other").is_none());
    }

    #[test]
    fn compares_like_javascript() {
        let (one, text) = (Value::Number(1.0), Value::from("1"));
        assert!(one.is_loosely_same(&text) && !one.is_same(&text));
        assert!(Value::Null.is_loosely_same(&Value::Undefined) && !Value::Null.is_loosely_same(&Value::Bool(false)));
        assert!(!Value::Number(f64::NAN).is_same(&Value::Number(f64::NAN)));
    }

    #[test]
    fn shows_values_as_they_are_written() {
        let fields = [("a".into(), Value::list([1.0.into(), "it's".into()])), ("b-c".into(), Value::Undefined)];
        assert_eq!(Value::object(fields.into_iter().collect()).show(), r#"{ a: [ 1, "it's" ], 'b-c': undefined }"#);
    }
}
