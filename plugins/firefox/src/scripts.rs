//! Runs scripts in the documents of a page, and finds the frame that a target names.

use std::{sync::atomic::Ordering, time::Duration};

use everytest_plugin_sdk::{ErrorCode, Json, PluginError, Result, from_json, phases, to_json};
use everytest_web::{
    WORLD,
    params::{Call, Elements, LoadState, Outcome, Point},
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json, value::RawValue};
use tokio::time::{Instant, sleep, timeout_at};

use crate::{
    bidi::is_gone,
    page::Page,
    remote,
    tab::{State, World},
};

/// How long the page may overrun its own deadline before we stop listening to it.
const GRACE: Duration = Duration::from_millis(500);
/// How long to wait before looking again for something in more than one document.
const PAUSE: Duration = Duration::from_millis(20);
/// How long to wait in a frame before looking again which one matches: at first, and at most.
const STAYS: [Duration; 2] = [Duration::from_millis(100), Duration::from_secs(1)];
/// Finds nothing in any document.
const NOTHING: &str = r#"[{"kind":"nothing"}]"#;
/// Stands in for the page's own world where scripts are off.
const PAGE_WORLD: &str = "everytest page";
const RUN: &str = "async (name, argument, timeout) => JSON.stringify(await __everytest.run(name, JSON.parse(argument), timeout))";
/// Answers the elements themselves, each with the window that it shows.
const FIND: &str = "async (argument, timeout) => {
    const outcome = await __everytest.run('find', JSON.parse(argument), timeout);
    const found = 'ok' in outcome || 'fresh' in outcome ? __everytest.found : [];
    return [JSON.stringify(outcome), ...found.flatMap((element) => [element, element.contentWindow ?? null])];
}";

/// Waits until the document has loaded, whether it came from an address or was written.
const LOADED: &str = "async (isParsed) => {
    const isThere = () => document.readyState === 'complete' || (isParsed && document.readyState === 'interactive');
    const [from, event] = isParsed ? [document, 'readystatechange'] : [window, 'load'];
    while (!isThere()) await new Promise((done) => from.addEventListener(event, done, { once: true }));
}";

/// What a call that kept its answer left in the page. Only objects have an `object`; the rest is its `value`.
#[derive(Serialize)]
struct Kept {
    object: Option<String>,
    value: Option<Value>,
    unserializable: Option<Value>,
    is_undefined: bool,
    is_element: bool,
    shown: Option<Value>,
    /// Nothing for the main one.
    frame: Option<String>,
}

/// Where a target leads: a frame, and what to find in it.
enum Place {
    Here {
        frame: String,
        target: Box<RawValue>,
    },
    /// The frame is not there yet, and why.
    Missing(String),
}

struct Node {
    /// Means the same element in every world.
    id: String,
    /// The frame that an element such as an `<iframe>` shows.
    frame: Option<String>,
}

impl Page {
    /// Calls a function of the injected script in the main frame. It waits inside the page until it can answer or
    /// `deadline` passes, and starts over when a navigation replaces the document under it.
    pub async fn inject<T: DeserializeOwned>(&self, function: &str, argument: &impl Serialize, deadline: Instant) -> Result<T> {
        let (root, argument) = (self.root(), to_json(argument)?);
        loop {
            if let Some(answer) = self.inject_in(&root, function, &argument, deadline).await? {
                return Ok(answer);
            }
        }
    }

    /// Like [`Self::inject`], in the frame that `target` leads to, which it answers too. `argument` is given what is
    /// left of the target there.
    pub async fn inject_at<T: DeserializeOwned, A: Serialize>(
        &self,
        target: &RawValue,
        function: &str,
        argument: impl Fn(&RawValue) -> A,
        deadline: Instant,
    ) -> Result<(T, String)> {
        let mut stay = first_stay(target);
        loop {
            let missing = match self.locate(target).await? {
                Place::Here { frame, target } => {
                    let argument = to_json(&argument(&target))?;
                    let look = async |patience| self.inject_for(&frame, function, &argument, patience, deadline).await;
                    match self.stay(look, deadline, &mut stay).await? {
                        Some(answer) => return Ok((answer, frame)),
                        None => continue,
                    }
                }
                Place::Missing(reason) => reason,
            };
            // What holds when there is no such element also holds when there is no such frame.
            let nothing = to_json(&argument(&RawValue::from_string(NOTHING.to_owned()).map_err(PluginError::internal)?))?;
            let root = self.root();
            match self.inject_in(&root, function, &nothing, Instant::now()).await {
                Ok(Some(answer)) => return Ok((answer, root)),
                Err(error) if error.code != ErrorCode::Timeout => return Err(error),
                Err(error) if Instant::now() >= deadline => {
                    return Err(PluginError::timeout(error.message.replace("no element matches", &missing)));
                }
                _ => phases::spend(phases::FIND, sleep(PAUSE)).await,
            }
        }
    }

    /// Gives `look` its patience. `None` when the document went away, but also when `look` waited for `stay` in vain:
    /// another frame may match by now, as in a page that loads the next one behind the one it shows.
    async fn stay<T>(
        &self,
        look: impl AsyncFnOnce(Duration) -> Result<Option<T>>,
        deadline: Instant,
        stay: &mut Option<Duration>,
    ) -> Result<Option<T>> {
        let left = deadline.saturating_duration_since(Instant::now());
        let Some(patience) = stay.filter(|stay| *stay < left) else { return look(left).await };
        // Only the function itself gives up early. One that a busy page keeps from running would act later on.
        match look(patience).await {
            Err(error) if error.code == ErrorCode::Timeout && Instant::now() < deadline => {
                *stay = Some((patience * 2).min(STAYS[1]));
                // What is there at the next look came about just now.
                self.held().is_fresh = true;
                Ok(None)
            }
            answer => answer,
        }
    }

    /// `None` when the document went away before it had loaded.
    pub async fn loaded(&self, frame: &str, until: LoadState, deadline: Instant) -> Result<Option<()>> {
        let is_parsed = json!({ "type": "boolean", "value": until == LoadState::DomContentLoaded });
        Ok(self.start(World::Injected, frame, LOADED, vec![is_parsed], false, deadline).await?.map(drop))
    }

    /// `None` when the document went away before the function answered.
    pub async fn inject_in<T: DeserializeOwned>(
        &self,
        frame: &str,
        function: &str,
        argument: &RawValue,
        deadline: Instant,
    ) -> Result<Option<T>> {
        self.inject_for(frame, function, argument, deadline.saturating_duration_since(Instant::now()), deadline).await
    }

    /// The function gives up after `patience`, and we no longer listen some time after `deadline`.
    async fn inject_for<T: DeserializeOwned>(
        &self,
        frame: &str,
        function: &str,
        argument: &RawValue,
        patience: Duration,
        deadline: Instant,
    ) -> Result<Option<T>> {
        let arguments = vec![text(function), text(argument.get()), millis(patience)];
        match self.run(World::Injected, frame, RUN, arguments, deadline).await? {
            Some(answer) => self.outcome(&answer).map(Some),
            None => Ok(None),
        }
    }

    fn outcome<T: DeserializeOwned>(&self, answer: &RawValue) -> Result<T> {
        match from_json::<Outcome>(Some(answer))?.noted() {
            Outcome::Ok(value) => from_json(Some(&*value)),
            Outcome::Fresh(value) => {
                self.held().is_fresh = true;
                from_json(Some(&*value))
            }
            Outcome::Timeout(message) => Err(PluginError::timeout(message)),
            Outcome::Invalid(message) => Err(PluginError::invalid(message)),
            Outcome::Waited(..) => Err(PluginError::internal("the page answered twice")),
        }
    }

    // --- frames ---

    /// Follows the parts of `target` that lead into other frames. Each is either the id of a frame, or comes after
    /// the parts that find the element showing it.
    async fn locate(&self, target: &RawValue) -> Result<Place> {
        #[derive(Deserialize)]
        struct Part<'a> {
            kind: &'a str,
            id: Option<&'a str>,
            object: Option<&'a str>,
            frame: Option<&'a str>,
        }
        let mut frame = self.root();
        let text = target.get();
        // Most targets stay in the main frame.
        if !text.contains(r#""kind":"frame""#) && !text.contains(r#""kind":"node""#) {
            return Ok(Place::Here { frame, target: target.to_owned() });
        }
        let mut rest: Vec<Box<RawValue>> = Vec::new();
        let parts: Vec<&RawValue> =
            serde_json::from_str(text).map_err(|e| PluginError::invalid(format!("invalid target: {e}")))?;
        for part in parts {
            match serde_json::from_str(part.get()) {
                Ok(Part { kind: "node", object: Some(object), frame: inside, .. }) => {
                    inside.unwrap_or(&self.tab.root).clone_into(&mut frame);
                    rest = vec![self.introduce(&frame, object).await?];
                }
                Ok(Part { kind: "frame", id: Some(id), .. }) => {
                    id.clone_into(&mut frame);
                    if !self.tab.state.borrow().frames.contains_key(&frame) {
                        return Err(PluginError::closed("the frame was detached"));
                    }
                }
                Ok(Part { kind: "frame", id: None, .. }) => {
                    let owner = to_json(&std::mem::take(&mut rest))?;
                    let scope = Elements { target: Some(&owner), ..Elements::default() };
                    let found = match self.nodes_in(&frame, &scope, Duration::ZERO, Instant::now()).await {
                        Err(error) if error.code == ErrorCode::Timeout => None,
                        found => found?.and_then(|nodes| nodes.into_iter().next()),
                    };
                    let Some(Node { frame: shown, .. }) = found else {
                        return Ok(Place::Missing("no frame matches".to_owned()));
                    };
                    frame = shown.ok_or_else(|| PluginError::invalid("the element is not a frame"))?;
                    if !self.tab.state.borrow().frames.contains_key(&frame) {
                        return Ok(Place::Missing("the frame has not loaded".to_owned()));
                    }
                }
                _ => rest.push(part.to_owned()),
            }
        }
        Ok(Place::Here { frame, target: to_json(&rest)? })
    }

    /// Tells our script about an element that a test holds. Answers the part of a target that finds it.
    async fn introduce(&self, frame: &str, object: &str) -> Result<Box<RawValue>> {
        let (_, node) = parts_of(object);
        let node = node.ok_or_else(|| PluginError::invalid("the object is not an element"))?;
        let function = "(element) => JSON.stringify(__everytest.introduce(element))";
        let deadline = Instant::now() + GRACE;
        let known = self.run(World::Injected, frame, function, vec![json!({ "sharedId": node })], deadline).await?;
        known.ok_or_else(navigated_away)
    }

    /// The frame that a held element shows, if it is one that does. The main frame is never one.
    pub async fn content_frame(&self, frame: Option<&str>, object: &str) -> Result<Option<String>> {
        let frame = frame.unwrap_or(&self.tab.root);
        let function = "(element) => element.contentWindow ?? null";
        let shown = self.start(World::Page, frame, function, vec![reference(object)], false, Instant::now() + GRACE).await?;
        Ok(shown.and_then(|shown| shown["value"]["context"].as_str().map(str::to_owned)))
    }

    /// The element of `parent` that shows `frame`.
    async fn owner_of(&self, parent: &str, frame: &str) -> Result<Value> {
        let locator = json!({ "type": "context", "value": { "context": frame } });
        let asked = json!({ "context": parent, "locator": locator, "serializationOptions": { "maxDomDepth": 0 } });
        let found: Value = self.tab.bidi.request("browsingContext.locateNodes", asked).await?;
        let node = found["nodes"][0]["sharedId"].as_str().ok_or_else(|| PluginError::internal("the frame has no element"))?;
        Ok(json!({ "sharedId": node }))
    }

    /// The element that shows `frame`, kept in the document around it.
    pub async fn frame_element(&self, frame: &str) -> Result<Json> {
        let parent = self.tab.state.borrow().frames.get(frame).and_then(|frame| frame.parent.clone());
        let parent = parent.ok_or_else(|| PluginError::closed("the frame was detached"))?;
        let owner = self.owner_of(&parent, frame).await?;
        self.keep_element(&parent, owner).await
    }

    /// The element that an event gave the number `node`, kept in the document of `frame`.
    pub async fn node_element(&self, frame: &str, node: i64) -> Result<Json> {
        self.keep_element(frame, json!({ "sharedId": self.known(node)? })).await
    }

    async fn keep_element(&self, frame: &str, element: Value) -> Result<Json> {
        let deadline = Instant::now() + GRACE;
        let kept = self.start(World::Page, frame, "(element) => element", vec![element], true, deadline).await?;
        to_json(&self.keep(frame, &kept.ok_or_else(navigated_away)?))
    }

    fn known(&self, node: i64) -> Result<String> {
        let known = usize::try_from(node).ok().and_then(|node| self.tab.nodes.lock().unwrap().get(node).cloned());
        known.ok_or_else(|| PluginError::invalid("no such element"))
    }

    /// The frame that `within` leads to, or the main one.
    pub async fn frame(&self, within: Option<&RawValue>, deadline: Instant) -> Result<String> {
        let Some(within) = within else { return Ok(self.root()) };
        loop {
            match self.locate(within).await? {
                Place::Here { frame, .. } => return Ok(frame),
                Place::Missing(reason) if Instant::now() >= deadline => return Err(PluginError::timeout(reason)),
                Place::Missing(_) => phases::spend(phases::FIND, sleep(PAUSE)).await,
            }
        }
    }

    /// Where a point of `frame` is in the window. Answers why not when something covers it there.
    pub async fn outwards(&self, frame: &str, point: Point, force: bool) -> Result<std::result::Result<Point, String>> {
        let (mut frame, mut point) = (frame.to_owned(), point);
        while frame != self.tab.root {
            let parent = self.tab.state.borrow().frames.get(&frame).and_then(|frame| frame.parent.clone());
            let Some(parent) = parent else { return Ok(Err("the frame was detached".to_owned())) };
            let outside = async {
                let owner = self.owner_of(&parent, &frame).await?;
                let function = "async (owner, point, force) =>
                    JSON.stringify(await __everytest.outwards(owner, JSON.parse(point), force, true))";
                let arguments = vec![owner, text(to_json(&point)?.get()), json!({ "type": "boolean", "value": force })];
                let deadline = Instant::now() + GRACE;
                let answer = self.run(World::Injected, &parent, function, arguments, deadline).await?;
                from_json::<std::result::Result<Point, String>>(Some(&*answer.ok_or_else(navigated_away)?))
            };
            match outside.await {
                Ok(Ok(outside)) => point = outside,
                Ok(Err(reason)) => return Ok(Err(reason)),
                // The documents changed in the meantime.
                Err(error) if error.code == ErrorCode::Internal => return Ok(Err(error.message)),
                Err(error) => return Err(error),
            }
            frame = parent;
        }
        Ok(Ok(point))
    }

    // --- the caller's own functions ---

    /// Runs the caller's own function in a frame. It is never repeated, as it may have effects.
    pub async fn evaluate(&self, frame: &str, call: &Call<'_>, deadline: Instant) -> Result<Json> {
        self.evaluate_with(frame, call, Vec::new(), deadline).await
    }

    async fn evaluate_with(&self, frame: &str, call: &Call<'_>, objects: Vec<Value>, deadline: Instant) -> Result<Json> {
        let handles = call.handles.iter().map(|object| reference(object));
        let arguments = std::iter::once(text(call.argument.get())).chain(objects).chain(handles).collect();
        self.run_kept(frame, call, "argument, ...more", "JSON.parse(argument), ...more", arguments, deadline)
            .await?
            .ok_or_else(navigated_away)
    }

    /// Like [`Self::evaluate`], and passes the elements of `scope` after the argument.
    pub async fn evaluate_on(&self, scope: &Elements<'_>, call: &Call<'_>, deadline: Instant) -> Result<Json> {
        let (frame, nodes) = self.nodes(scope, deadline).await?;
        let nodes = nodes.into_iter().map(|node| json!({ "sharedId": node })).collect();
        self.evaluate_with(&frame, call, nodes, deadline).await
    }

    /// Calls the function with the milliseconds left as its second argument, until it answers something. It waits
    /// inside the page, and starts over in the next document when the page navigates.
    pub async fn wait_for_function(&self, within: Option<&RawValue>, call: &Call<'_>, deadline: Instant) -> Result<Json> {
        loop {
            let frame = self.frame(within, deadline).await?;
            let handles = call.handles.iter().map(|object| reference(object));
            let arguments = [text(call.argument.get()), left(deadline)].into_iter().chain(handles).collect();
            let given = "JSON.parse(argument), ...more";
            match self.run_kept(&frame, call, "argument, ...more", given, arguments, deadline).await? {
                Some(answer) if answer.get() == "null" => return Err(PluginError::timeout("the condition did not come true")),
                Some(answer) => return Ok(answer),
                None => {}
            }
        }
    }

    /// Runs `function` where a page called the test from. A place that is gone needs no answer.
    pub async fn answer_call(&self, realm: &str, function: &str, argument: &RawValue) -> Result<()> {
        let call = json!({
            "functionDeclaration": format!("(argument) => {{ ({function})(JSON.parse(argument)); }}"),
            "arguments": [text(argument.get())], "awaitPromise": false, "target": { "realm": realm },
        });
        match self.tab.bidi.send("script.callFunction", call).await {
            Err(error) if is_gone(&error) => Ok(()),
            outcome => outcome.map(drop),
        }
    }

    /// Lets the page forget an object that a call kept.
    pub fn release(&self, frame: Option<&str>, object: &str) {
        let (handle, _) = parts_of(object);
        let target = json!({ "context": frame.unwrap_or(&self.tab.root) });
        drop(self.tab.bidi.send("script.disown", json!({ "handles": [handle], "target": target })));
    }

    /// Chooses the files at `paths` in a file input.
    pub async fn set_files(&self, scope: &Elements<'_>, paths: &[String], deadline: Instant) -> Result<()> {
        self.let_draw().await;
        let (frame, nodes) = self.nodes(scope, deadline).await?;
        for node in nodes {
            let asked = json!({ "context": frame, "element": { "sharedId": node }, "files": paths });
            self.tab.bidi.send("input.setFiles", asked).await?;
        }
        Ok(())
    }

    /// The elements that `scope` finds, and their frame.
    async fn nodes(&self, scope: &Elements<'_>, deadline: Instant) -> Result<(String, Vec<String>)> {
        if let Some(node) = scope.node {
            let known = self.known(node)?;
            return Ok((scope.frame.map_or_else(|| self.root(), str::to_owned), vec![known]));
        }
        let target = scope.target.unwrap_or(RawValue::NULL);
        let mut stay = first_stay(target);
        loop {
            let nodes = match self.locate(target).await? {
                Place::Here { frame, target } => {
                    let scope = Elements { target: Some(&target), ..*scope };
                    let look = async |patience| self.nodes_in(&frame, &scope, patience, deadline).await;
                    self.stay(look, deadline, &mut stay).await?.map(|nodes| (frame, nodes))
                }
                Place::Missing(_) if scope.all => return Ok((self.root(), Vec::new())),
                Place::Missing(reason) if Instant::now() >= deadline => return Err(PluginError::timeout(reason)),
                Place::Missing(_) => None,
            };
            match nodes {
                Some((frame, nodes)) => return Ok((frame, nodes.into_iter().map(|node| node.id).collect())),
                None => phases::spend(phases::FIND, sleep(PAUSE)).await,
            }
        }
    }

    /// `None` when the document went away meanwhile.
    async fn nodes_in(
        &self,
        frame: &str,
        scope: &Elements<'_>,
        patience: Duration,
        deadline: Instant,
    ) -> Result<Option<Vec<Node>>> {
        let arguments = vec![text(to_json(scope)?.get()), millis(patience)];
        let Some(answer) = self.start(World::Injected, frame, FIND, arguments, false, deadline).await? else { return Ok(None) };
        let answer = answer["value"].as_array().cloned().unwrap_or_default();
        let [outcome, found @ ..] = &answer[..] else { return Ok(None) };
        let outcome = outcome["value"].as_str().unwrap_or("null").to_owned();
        self.outcome::<u32>(&RawValue::from_string(outcome).map_err(PluginError::internal)?)?;
        let node = |pair: &[Value; 2]| {
            let frame = pair[1]["value"]["context"].as_str().map(str::to_owned);
            Some(Node { id: pair[0]["sharedId"].as_str()?.to_owned(), frame })
        };
        Ok(Some(found.as_chunks().0.iter().filter_map(node).collect()))
    }

    /// Runs a function that answers in JSON. `None` when the document went away before it did.
    pub async fn run(
        &self,
        world: World,
        frame: &str,
        declaration: &str,
        arguments: Vec<Value>,
        deadline: Instant,
    ) -> Result<Option<Json>> {
        let Some(answer) = self.start(world, frame, declaration, arguments, false, deadline).await? else { return Ok(None) };
        let answer = answer["value"].as_str().unwrap_or("null").to_owned();
        RawValue::from_string(answer).map(Some).map_err(PluginError::internal)
    }

    /// Runs the caller's function, whose answer may stay in the page. That it is `null` is said plainly.
    async fn run_kept(
        &self,
        frame: &str,
        call: &Call<'_>,
        takes: &str,
        given: &str,
        arguments: Vec<Value>,
        deadline: Instant,
    ) -> Result<Option<Json>> {
        self.has_run_script.store(true, Ordering::Relaxed);
        let function = &call.function;
        if !call.keep {
            let declaration = format!("async ({takes}) => JSON.stringify(await ({function}\n)({given}))");
            return self.run(World::Page, frame, &declaration, arguments, deadline).await;
        }
        let declaration = format!("({takes}) => ({function}\n)({given})");
        let Some(kept) = self.start(World::Page, frame, &declaration, arguments, true, deadline).await? else {
            return Ok(None);
        };
        if kept["type"] == "null" {
            return Ok(Some(RawValue::NULL.to_owned()));
        }
        to_json(&self.keep(frame, &kept)).map(Some)
    }

    fn keep(&self, frame: &str, kept: &Value) -> Kept {
        let told = remote::describe(kept);
        let given = |name: &str| told.get(name).filter(|value| !value.is_null()).cloned();
        let object = kept["handle"].as_str().map(|handle| match kept["sharedId"].as_str() {
            Some(node) => format!("{handle} {node}"),
            None => handle.to_owned(),
        });
        Kept {
            is_undefined: kept["type"] == "undefined",
            is_element: kept["type"] == "node",
            value: if object.is_some() { None } else { given("value") },
            object,
            unserializable: given("unserializableValue"),
            shown: given("description"),
            frame: self.tab.frame_id(frame),
        }
    }

    /// Calls a function and answers what the browser says of its answer.
    pub async fn start(
        &self,
        world: World,
        frame: &str,
        declaration: &str,
        arguments: Vec<Value>,
        keeps: bool,
        deadline: Instant,
    ) -> Result<Option<Value>> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Returned {
            result: Option<Value>,
            exception_details: Option<Exception>,
        }
        #[derive(Deserialize)]
        struct Exception {
            text: String,
        }
        let is_ready = |state: &State| state.frames.get(frame).is_none_or(|frame| frame.has(world));
        self.wait(deadline + GRACE, || "the page has no document to run in".into(), is_ready).await?;
        let gone = |state: &State| state.frames.get(frame).map(|frame| frame.gone);
        let before = gone(&self.tab.state.borrow());
        if before.is_none() {
            return Ok(None);
        }
        let target = match world {
            World::Injected => json!({ "context": frame, "sandbox": WORLD }),
            // Without scripts nothing that waits would ever end in the page's own world.
            World::Page if self.java_script_disabled.load(Ordering::Relaxed) => {
                json!({ "context": frame, "sandbox": PAGE_WORLD })
            }
            World::Page => json!({ "context": frame }),
        };

        let reply = self.tab.bidi.send(
            "script.callFunction",
            json!({
                "functionDeclaration": declaration, "arguments": arguments, "target": target, "awaitPromise": true,
                "resultOwnership": if keeps { "root" } else { "none" },
                "serializationOptions": { "maxDomDepth": 0, "maxObjectDepth": 1 },
                "userActivation": matches!(world, World::Page),
            }),
        );
        // The browser does not answer once the document is gone.
        let is_over = |state: &State| gone(state) != before;
        let mut state = self.tab.state.subscribe();
        let reply = tokio::select! {
            biased;
            reply = timeout_at(deadline + GRACE, reply) => reply.map_err(|_| PluginError::timeout("the page stopped responding"))?,
            _ = state.wait_for(is_over) => return Ok(None),
        };
        match reply {
            Ok(reply) => {
                let returned: Returned = from_json(Some(&*reply))?;
                match returned.exception_details {
                    Some(exception) => Err(PluginError::internal(exception.text)),
                    None => Ok(returned.result),
                }
            }
            Err(error) if is_gone(&error) => Ok(None),
            Err(error) => Err(error),
        }
    }
}

fn text(value: &str) -> Value {
    json!({ "type": "string", "value": value })
}

/// The milliseconds until `deadline`, as an argument.
fn left(deadline: Instant) -> Value {
    millis(deadline.saturating_duration_since(Instant::now()))
}

fn millis(time: Duration) -> Value {
    // Cut to whole ones, the page would give up before its time. Larger numbers mean nothing to timers.
    json!({ "type": "number", "value": time.as_nanos().div_ceil(1_000_000).min(u128::from(u32::MAX >> 1)) as u64 })
}

/// How long to wait in the frame that `target` leads to, before looking again. Nothing in the main one, which stays.
fn first_stay(target: &RawValue) -> Option<Duration> {
    target.get().contains(r#""kind":"frame""#).then_some(STAYS[0])
}

/// The handle of a kept object, and what names it in every world if it is an element.
fn parts_of(object: &str) -> (&str, Option<&str>) {
    object.split_once(' ').map_or((object, None), |(handle, node)| (handle, Some(node)))
}

fn reference(object: &str) -> Value {
    json!({ "handle": parts_of(object).0 })
}

fn navigated_away() -> PluginError {
    PluginError::internal("the page navigated away while the script was running")
}
