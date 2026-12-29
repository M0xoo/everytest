//! The documents of a page: the main one, those in its frames, and locators into frames.

use std::{
    cell::RefCell,
    collections::HashMap,
    pin::pin,
    rc::{Rc, Weak},
};

use everytest_language::Name;
use indexmap::IndexMap;
use serde::Deserialize;
use serde_json::{Value as Json, json};

use super::{
    World,
    browser::{DELEGATED, Locator, Page, Params, argument, failed, options, params, plain},
    events::{Accepts, Emitter},
    handles::{self, JsHandle, PageCall},
    journal::perform,
    network, scripts,
    selector::{self, Part},
    steps::record,
    value::{Flow, Host, Local, Stop, Value},
    values::unpack,
};

/// What the plugin told about a frame.
#[derive(Clone, Deserialize)]
pub struct Told {
    pub frame: String,
    parent: Option<String>,
    #[serde(default)]
    name: String,
    url: String,
}

/// The frames of a page, except the main one.
#[derive(Default)]
pub struct Frames {
    known: RefCell<IndexMap<String, Told>>,
    /// The same frame is always the same object for the test. The main one has no id.
    given: RefCell<HashMap<Option<String>, Weak<Frame>>>,
}

impl Frames {
    /// The event a listener hears.
    pub fn update(&self, told: Told) -> &'static str {
        let is_new = self.known.borrow_mut().insert(told.frame.clone(), told).is_none();
        if is_new { "frameattached" } else { "framenavigated" }
    }

    pub fn remove(&self, id: &str) {
        self.known.borrow_mut().shift_remove(id);
    }

    fn told(&self, id: &str) -> Option<Told> {
        self.known.borrow().get(id).cloned()
    }

    fn inside(&self, parent: Option<&str>) -> Vec<String> {
        let known = self.known.borrow();
        known.values().filter(|frame| frame.parent.as_deref() == parent).map(|frame| frame.frame.clone()).collect()
    }

    fn all(&self) -> Vec<String> {
        self.known.borrow().keys().cloned().collect()
    }
}

/// One document of a page.
pub struct Frame {
    page: Rc<Page>,
    /// Nothing for the main one.
    id: Option<String>,
}

impl Frame {
    pub fn of(page: &Rc<Page>, id: Option<&str>) -> Rc<Self> {
        let id = id.map(str::to_owned);
        let mut given = page.frames.given.borrow_mut();
        if let Some(frame) = given.get(&id).and_then(Weak::upgrade) {
            return frame;
        }
        let frame = Rc::new(Self { page: Rc::clone(page), id: id.clone() });
        given.insert(id, Rc::downgrade(&frame));
        frame
    }

    fn told(&self) -> Option<Told> {
        self.page.frames.told(self.id.as_ref()?)
    }

    fn url(&self) -> String {
        if self.id.is_none() { self.page.url() } else { self.told().map_or_else(String::new, |told| told.url) }
    }

    /// How a report calls it.
    fn title(&self) -> &'static str {
        if self.id.is_some() { "frame" } else { "page" }
    }

    fn prefix(&self) -> Vec<Part> {
        self.id.iter().map(|id| json!({ "kind": "frame", "id": id })).collect()
    }

    /// What tells the plugin which document an action is about.
    fn within(&self, mut asked: Params) -> Params {
        if self.id.is_some() {
            asked.insert("within".to_owned(), self.prefix().into());
        }
        asked
    }

    /// Runs a function in it, which is no step of its own.
    pub async fn run(&self, world: &World, function: &Value, given: Value) -> Flow<()> {
        let asked = PageCall::new(function, "argument", given).params(world)?;
        let ran = self.page.ask(world, "evaluate", self.within(asked), None).await;
        ran.map(drop).map_err(|error| Stop::error(error.message))
    }

    fn locator(&self, parts: Vec<Part>, title: String) -> Flow<Locator> {
        Ok(Locator { page: Rc::clone(&self.page), parts: selector::join(&self.prefix(), self.page.shown.resolve(parts))?, title })
    }

    pub fn find(&self, world: &World, selector: &str) -> Flow<Locator> {
        self.locator(selector::parse(selector, &world.selectors)?, format!("{}.locator('{selector}')", self.title()))
    }

    fn first_of(&self, world: &World, selector: &str) -> Flow<Locator> {
        let mut locator = self.find(world, selector)?;
        locator.parts.push(json!({ "kind": "nth", "index": 0 }));
        Ok(locator)
    }

    /// What pages and frames have in common; nothing if `method` is not part of that.
    pub async fn try_call(&self, world: &Rc<World>, method: &Name, arguments: &[Value]) -> Flow<Option<Value>> {
        if let Some((parts, title)) = selector::find(world, method, arguments)? {
            return Ok(Some(Value::Host(Rc::new(self.locator(parts, format!("{}.{title}", self.title()))?))));
        }
        let page = &self.page;
        let first = argument(arguments, 0);
        let shown = first.to_text();
        let rest = || arguments.iter().skip(1).cloned().collect::<Vec<_>>();
        let given = options(arguments.get(1));
        let limit = given.get("timeout").and_then(Value::as_number).or(page.navigation_timeout.get());
        let until = given.get("waitUntil").and_then(Value::to_json);
        let title = || format!("{}.{method}()", self.title());
        let about = || format!("{}.{method}('{shown}')", self.title());
        Ok(Some(match &**method {
            "goto" => {
                let url = page.context.resolve(&shown);
                let referrer = page.referer(&given)?;
                let asked = params([("url", url.into()), ("referrer", referrer.into()), ("until", until.unwrap_or_default())]);
                page.navigate(world, self.id.as_ref(), about, "goto", self.within(asked), limit).await?
            }
            "waitForLoadState" => {
                let until = if first.is_nothing() { "load" } else { &shown };
                let title = || format!("{}.{method}('{until}')", self.title());
                let asked = self.within(params([("until", until.into())]));
                plain(page.step(world, title, "wait_for_load", asked, limit).await?)
            }
            "waitForURL" => {
                if first.is_function() {
                    self.arrive(world, &title, &first, until, limit, false).await?;
                    return Ok(Some(Value::Undefined));
                }
                let expected = page.context.url_pattern(&first)?.to_json().unwrap_or_default();
                let work = async {
                    let asked = params([("matcher", "toHaveURL".into()), ("expected", expected), ("not", false.into())]);
                    page.ask(world, "expect", self.within(asked), limit).await?;
                    let until = until.unwrap_or_else(|| "load".into());
                    if until != "commit" {
                        page.ask(world, "wait_for_load", self.within(params([("until", until)])), limit).await?;
                    }
                    Ok(())
                };
                record(world, about, "call", async { work.await.map_err(|error| failed(&about(), &error)) }).await?;
                Value::Undefined
            }
            "waitForNavigation" => {
                let given = options(arguments.first());
                let limit = given.get("timeout").and_then(Value::as_number).or(page.navigation_timeout.get());
                let until = given.get("waitUntil").and_then(Value::to_json);
                let wanted = page.context.url_pattern(&given.get("url").cloned().unwrap_or_default())?;
                page.watch_document(world, self.id.as_ref())?;
                self.arrive(world, &title, &wanted, until, limit, true).await?;
                page.traffic.document(self.id.as_ref()).await?
            }
            "waitForSelector" => handles::wait_for(world, self.first_of(world, &shown)?, rest()).await?,
            "url" => self.url().into(),
            "title" | "content" => plain(page.step(world, title, method, self.within(Params::new()), None).await?),
            "evaluate" => {
                let asked = PageCall::new(&first, "argument", argument(arguments, 1)).params(world)?;
                unpack(page.step(world, title, "evaluate", self.within(asked), None).await?.as_ref())
            }
            "evaluateHandle" => {
                let call = PageCall { keep: true, ..PageCall::new(&first, "argument", argument(arguments, 1)) };
                let kept = page.step(world, title, "evaluate", self.within(call.params(world)?), None).await?;
                Value::Host(JsHandle::read(world, page, kept.as_ref())?)
            }
            "$" => handles::hold_first(world, &self.find(world, &shown)?).await?,
            "$$" => {
                let held = handles::hold_all(world, &self.find(world, &shown)?).await?;
                Value::list(held.into_iter().map(|held| Value::Host(held as _)))
            }
            "$eval" => Rc::new(self.first_of(world, &shown)?).call(Rc::clone(world), "evaluate".into(), rest()).await?,
            "$$eval" => Rc::new(self.find(world, &shown)?).call(Rc::clone(world), "evaluateAll".into(), rest()).await?,
            "frameLocator" => {
                let title = format!("{}.frameLocator('{shown}')", self.title());
                Value::Host(Rc::new(FrameLocator { owner: Locator { title, ..self.find(world, &shown)? } }))
            }
            "dragAndDrop" => {
                let target = Value::Host(Rc::new(self.first_of(world, &argument(arguments, 1).to_text())?));
                let source = Rc::new(self.first_of(world, &shown)?);
                source.call(Rc::clone(world), "dragTo".into(), vec![target, argument(arguments, 2)]).await?
            }
            // The older style, where the page takes the selector itself.
            name if DELEGATED.contains(&name) => {
                let is_strict = arguments.last().is_some_and(|last| last.field("strict").is_true());
                let locator = if is_strict { self.find(world, &shown)? } else { self.first_of(world, &shown)? };
                Rc::new(locator).call(Rc::clone(world), method.clone(), rest()).await?
            }
            name if scripts::IN_FRAMES.contains(&name) => {
                let within = |asked| self.within(asked);
                scripts::call_in_frame(page, world, self.title(), within, name, arguments).await?
            }
            _ => return Ok(None),
        }))
    }

    /// Waits until the frame shows an address that is `wanted`, one that is new to it if `is_new`.
    async fn arrive(
        &self,
        world: &Rc<World>,
        title: &impl Fn() -> String,
        wanted: &Value,
        until: Option<Json>,
        limit: Option<f64>,
        is_new: bool,
    ) -> Flow<()> {
        let is_there = |url: String| {
            let (world, wanted) = (Rc::clone(world), wanted.clone());
            async move { Ok(wanted.is_nothing() || network::is_meant(&world, &wanted, &url).await?) }
        };
        let id = self.id.clone();
        let accepts: Accepts = Rc::new({
            let wanted = wanted.clone();
            move |world, frame| {
                let (id, wanted) = (id.clone(), wanted.clone());
                Box::pin(async move {
                    let frame = frame.as_host::<Self>().filter(|frame| frame.id == id);
                    let Some(url) = frame.map(|frame| frame.url()) else { return Ok(false) };
                    Ok(wanted.is_nothing() || network::is_meant(&world, &wanted, &url).await?)
                })
            }
        });
        let time = world.time_left(limit);
        let arrival = async {
            let moved = self.page.listeners().next("framenavigated", accepts, time, "navigation");
            let mut moved = pin!(moved);
            if !is_new {
                // It listens before it looks, so that nothing is missed in between.
                tokio::select! {
                    biased;
                    arrived = &mut moved => return arrived.map(drop),
                    is_there = is_there(self.url()) => if is_there? { return Ok(()) },
                }
            }
            moved.await.map(drop)
        };
        let work = async {
            let arrival = perform(world, title, false, None, arrival).await;
            arrival
                .unwrap_or_else(|_| Err(Stop::error("the test changed before the step it stopped at")))
                .map_err(|stop| stop.reword(|message| format!("{}: {message}", title())))?;
            let until = until.unwrap_or_else(|| "load".into());
            if until != "commit" {
                let asked = self.within(params([("until", until)]));
                self.page.ask(world, "wait_for_load", asked, limit).await.map_err(|error| failed(&title(), &error))?;
            }
            Ok(())
        };
        record(world, title, "call", work).await
    }
}

/// The frame that has the name, or the name and address, that a test asks for.
pub async fn named(page: &Rc<Page>, world: &Rc<World>, wanted: &Value) -> Flow<Value> {
    let (name, url) =
        if wanted.as_text().is_some() { (wanted.clone(), Value::Undefined) } else { (wanted.field("name"), wanted.field("url")) };
    if name.is_nothing() && url.is_nothing() {
        return Err(Stop::error("page.frame(): Either name or url matcher should be specified"));
    }
    let url = if url.is_nothing() { url } else { page.context.url_pattern(&url)? };
    for frame in all(page) {
        let is_named = name.as_text().is_none_or(|name| frame.told().is_some_and(|told| *told.name == **name));
        if is_named && (url.is_nothing() || network::is_meant(world, &url, &frame.url()).await?) {
            return Ok(Value::Host(frame));
        }
    }
    Ok(Value::Null)
}

pub fn all(page: &Rc<Page>) -> Vec<Rc<Frame>> {
    std::iter::once(Frame::of(page, None)).chain(page.frames.all().iter().map(|id| Frame::of(page, Some(id)))).collect()
}

impl Host for Frame {
    fn kind(&self) -> &'static str {
        "frame"
    }

    fn call(self: Rc<Self>, world: Rc<World>, method: Name, arguments: Vec<Value>) -> Local<Flow<Value>> {
        Box::pin(async move {
            // The browser gives a frame a new number every time, which nobody could recognize later.
            if self.id.is_some() {
                world.cannot_repeat();
            }
            if let Some(answer) = self.try_call(&world, &method, &arguments).await? {
                return Ok(answer);
            }
            let page = &self.page;
            Ok(match &*method {
                "page" => Value::Host(Rc::clone(page) as _),
                "name" => self.told().map(|told| told.name).unwrap_or_default().into(),
                "isDetached" => (self.id.is_some() && self.told().is_none()).into(),
                "frameElement" => {
                    let Some(id) = &self.id else { return Err(Stop::error("Frame has been detached.")) };
                    let owner = page.tell_plugin(&world, "frame_element", json!({ "frame": id })).await?;
                    Value::Host(JsHandle::read(&world, page, owner.as_ref())?)
                }
                "parentFrame" => match &self.id {
                    None => Value::Null,
                    Some(_) => Value::Host(Frame::of(page, self.told().and_then(|told| told.parent).as_deref())),
                },
                "childFrames" => {
                    let children = page.frames.inside(self.id.as_deref());
                    Value::list(children.iter().map(|id| Value::Host(Frame::of(page, Some(id)) as _)))
                }
                "waitForTimeout" => return Rc::clone(page).call(world, method, arguments).await,
                _ => return Err(Stop::gap(format_args!("frame.{method}()"))),
            })
        })
    }
}

/// Finds elements inside the frame that an element such as an `<iframe>` shows.
pub struct FrameLocator {
    owner: Locator,
}

impl FrameLocator {
    pub fn of(owner: &Locator) -> Self {
        Self { owner: Locator { title: format!("{}.contentFrame()", owner.title), ..owner.clone() } }
    }
}

impl Host for FrameLocator {
    fn kind(&self) -> &'static str {
        "frameLocator"
    }

    fn describe(&self) -> String {
        self.owner.title.clone()
    }

    fn call(self: Rc<Self>, world: Rc<World>, method: Name, arguments: Vec<Value>) -> Local<Flow<Value>> {
        let find = |world: &World| {
            let owner = &self.owner;
            let inside = |parts: Vec<Part>| {
                let mut inside = owner.parts.clone();
                inside.push(json!({ "kind": "frame" }));
                selector::join(&inside, parts)
            };
            let which = |index: Json, title: &str| {
                let mut owner = Locator { title: format!("{}.{title}", owner.title), ..owner.clone() };
                owner.parts.push(json!({ "kind": "nth", "index": index }));
                Value::Host(Rc::new(Self { owner }))
            };
            let first = argument(&arguments, 0);
            if let Some((parts, title)) = selector::find(world, &method, &arguments)? {
                let title = format!("{}.{title}", owner.title);
                return Ok(Value::Host(Rc::new(Locator { page: Rc::clone(&owner.page), parts: inside(parts)?, title }) as _));
            }
            Ok(match &*method {
                "frameLocator" => {
                    let shown = first.to_text();
                    let title = format!("{}.frameLocator('{shown}')", owner.title);
                    let parts = inside(selector::parse(&shown, &world.selectors)?)?;
                    Value::Host(Rc::new(Self { owner: Locator { page: Rc::clone(&owner.page), parts, title } }))
                }
                "owner" => Value::Host(Rc::new(owner.clone())),
                "first" => which(0.into(), "first()"),
                "last" => which((-1).into(), "last()"),
                "nth" => which(first.to_json().unwrap_or_default(), &format!("nth({})", first.show())),
                _ => return Err(Stop::gap(format_args!("frameLocator.{method}()"))),
            })
        };
        Box::pin(std::future::ready(find(&world)))
    }
}
