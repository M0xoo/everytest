//! Runs scripts in the documents of a tab, and finds the frame that a target names.

use std::{pin::pin, sync::atomic::Ordering, time::Duration};

use everytest_plugin_sdk::{ErrorCode, Json, PluginError, Result, from_json, phases, to_json};
use everytest_web::params::{Call, Elements, Outcome, Point};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{json, value::RawValue};
use tokio::time::{Instant, interval, sleep, timeout_at};

use crate::{
    cdp::SESSION_GONE,
    electron::NODE,
    page::Page,
    tab::{ExceptionDetails, State, World},
};

const GROUP: &str = "elements";
/// How long the page may overrun its own deadline before we stop listening to it.
const GRACE: Duration = Duration::from_millis(500);
/// How long to wait before looking again for something in more than one document.
const PAUSE: Duration = Duration::from_millis(20);
/// How often our script goes on in a page without scripts, where it has no timer: about once per picture.
const TICK: Duration = Duration::from_millis(16);
/// How long to wait in a frame before looking again which one matches: at first, and at most.
const STAYS: [Duration; 2] = [Duration::from_millis(100), Duration::from_secs(1)];
/// Finds nothing in any document.
const NOTHING: &str = r#"[{"kind":"nothing"}]"#;

/// What a call that kept its answer left in the page. Only objects have an `object`; the rest is its `value`.
#[derive(Serialize)]
struct Kept {
    object: Option<String>,
    value: Option<Json>,
    unserializable: Option<String>,
    is_undefined: bool,
    is_element: bool,
    shown: Option<String>,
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
    /// The page could not say yet whether the frame is there, and why.
    Unknown(String),
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Object {
    object_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Node {
    backend_node_id: i64,
    /// The frame that an element such as an `<iframe>` shows.
    frame_id: Option<String>,
}

/// What a script answered.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Remote {
    r#type: String,
    subtype: Option<String>,
    object_id: Option<String>,
    value: Option<Json>,
    unserializable_value: Option<String>,
    description: Option<String>,
}

/// What a function of the injected script mostly waits for.
fn waited_for(function: &str) -> &'static str {
    match function {
        "expect" | "wait_for" => phases::CONDITION,
        "rest" => phases::SLEEP,
        _ => phases::FIND,
    }
}

impl Page {
    /// The id of the main frame.
    pub fn root(&self) -> String {
        self.tab.root.clone()
    }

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
                    match self.stay_in(&frame, function, &to_json(&argument(&target))?, deadline, &mut stay).await? {
                        Some(answer) => return Ok((answer, frame)),
                        None => continue,
                    }
                }
                Place::Missing(reason) => reason,
                Place::Unknown(reason) if Instant::now() >= deadline => return Err(PluginError::timeout(reason)),
                Place::Unknown(_) => {
                    phases::spend(phases::FIND, sleep(PAUSE)).await;
                    continue;
                }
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

    /// Like [`Self::inject_in`], but also `None` when it waited for `stay` in vain: another frame may match by now, as
    /// in a page that loads the next one behind the one it shows.
    async fn stay_in<T: DeserializeOwned>(
        &self,
        frame: &str,
        function: &str,
        argument: &RawValue,
        deadline: Instant,
        stay: &mut Option<Duration>,
    ) -> Result<Option<T>> {
        let left = deadline.saturating_duration_since(Instant::now());
        let Some(patience) = stay.filter(|stay| *stay < left) else {
            return self.inject_in(frame, function, argument, deadline).await;
        };
        // Only the function itself gives up early. One that a busy page keeps from running would act later on.
        match self.inject_for(frame, function, argument, patience, deadline).await {
            Err(error) if error.code == ErrorCode::Timeout && Instant::now() < deadline => {
                *stay = Some((patience * 2).min(STAYS[1]));
                // What is there at the next look came about just now.
                self.held().is_fresh = true;
                Ok(None)
            }
            answer => answer,
        }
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
        let left = milliseconds(patience);
        let arguments = json!([{ "value": function }, { "value": argument }, { "value": left }]);
        let declaration = "(name, argument, timeout) => __everytest.run(name, argument, timeout)";
        let began = Instant::now();
        let Some(result) = self.run(World::Injected, frame, declaration, arguments, deadline).await? else {
            // What the page had noted went away with it.
            phases::note(waited_for(function), None, began, began.elapsed());
            return Ok(None);
        };
        match from_json::<Outcome>(Some(&*result))?.noted() {
            Outcome::Ok(value) => from_json(Some(&*value)).map(Some),
            Outcome::Fresh(value) => {
                self.held().is_fresh = true;
                from_json(Some(&*value)).map(Some)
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
        for part in parse::<Vec<&RawValue>>(target)? {
            match serde_json::from_str(part.get()) {
                Ok(Part { kind: "node", object: Some(object), frame: inside, .. }) => {
                    inside.unwrap_or(&self.tab.root).clone_into(&mut frame);
                    rest = vec![self.introduce(&frame, object).await?];
                }
                Ok(Part { kind: "frame", id: Some(id), .. }) => {
                    id.clone_into(&mut frame);
                    if self.tab.state.borrow().place(&frame).is_none() {
                        return Err(PluginError::closed("the frame was detached"));
                    }
                }
                Ok(Part { kind: "frame", id: None, .. }) => {
                    let owner = to_json(&std::mem::take(&mut rest))?;
                    let scope = Elements { target: Some(&owner), ..Elements::default() };
                    let found = match self.nodes_in(&frame, &scope, Instant::now(), &mut None).await {
                        Err(error) if error.code == ErrorCode::Timeout && error.message == "no element matches" => {
                            return Ok(Place::Missing("no frame matches".to_owned()));
                        }
                        Err(error) if error.code == ErrorCode::Timeout => return Ok(Place::Unknown(error.message)),
                        found => found?,
                    };
                    let Some(Node { frame_id, .. }) = found.into_iter().flatten().next() else {
                        return Ok(Place::Missing("no frame matches".to_owned()));
                    };
                    frame = frame_id.ok_or_else(|| PluginError::invalid("the element is not a frame"))?;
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
        #[derive(Deserialize)]
        struct Returned {
            result: Known,
        }
        #[derive(Deserialize)]
        struct Known {
            value: Json,
        }
        let node = self.describe(frame, object).await?.backend_node_id;
        let world = self.context(frame, World::Injected).ok_or_else(navigated_away)?;
        let object = self.resolve(frame, node, world).await?;
        let call = json!({
            "functionDeclaration": "function () { return __everytest.introduce(this); }",
            "objectId": object.object_id,
            "returnByValue": true,
        });
        let returned: Returned = from_json(Some(&*self.tab.send_to(frame, "Runtime.callFunctionOn", call).await?))?;
        Ok(returned.result.value)
    }

    async fn describe(&self, frame: &str, object: &str) -> Result<Node> {
        #[derive(Deserialize)]
        struct Described {
            node: Node,
        }
        let described = self.tab.send_to(frame, "DOM.describeNode", json!({ "objectId": object })).await?;
        Ok(from_json::<Described>(Some(&*described))?.node)
    }

    /// The object that an element is in the world with the script context `world`.
    fn resolve(&self, frame: &str, node: i64, world: i64) -> impl Future<Output = Result<Object>> + use<> {
        #[derive(Deserialize)]
        struct Resolved {
            object: Object,
        }
        let node = json!({ "backendNodeId": node, "executionContextId": world, "objectGroup": GROUP });
        let asked = self.tab.send_to(frame, "DOM.resolveNode", node);
        async { Ok(from_json::<Resolved>(Some(&*asked.await?))?.object) }
    }

    /// The frame that a held element shows, if it is one that does. The main frame is never one.
    pub async fn content_frame(&self, frame: Option<&str>, object: &str) -> Result<Option<String>> {
        Ok(self.describe(frame.unwrap_or(&self.tab.root), object).await?.frame_id)
    }

    /// The element that shows `frame`, kept in the document around it.
    pub async fn frame_element(&self, frame: &str) -> Result<Json> {
        let parent = self.tab.state.borrow().frames.get(frame).and_then(|frame| frame.parent.clone());
        let parent = parent.ok_or_else(|| PluginError::closed("the frame was detached"))?;
        let owner = self.tab.send_to(&parent, "DOM.getFrameOwner", json!({ "frameId": frame })).await?;
        let Node { backend_node_id: node, .. } = from_json(Some(&*owner))?;
        self.node_element(&parent, node).await
    }

    /// The element with the browser's own number `node`, kept in the document of `frame`.
    pub async fn node_element(&self, frame: &str, node: i64) -> Result<Json> {
        #[derive(Deserialize)]
        struct Resolved {
            object: Remote,
        }
        let world = self.context(frame, World::Page).ok_or_else(navigated_away)?;
        let asked = json!({ "backendNodeId": node, "executionContextId": world });
        let Resolved { object } = from_json(Some(&*self.tab.send_to(frame, "DOM.resolveNode", asked).await?))?;
        to_json(&self.keep(frame, object))
    }

    /// The frame that `within` leads to, or the main one.
    pub async fn frame(&self, within: Option<&RawValue>, deadline: Instant) -> Result<String> {
        let Some(within) = within else { return Ok(self.root()) };
        loop {
            match self.locate(within).await? {
                Place::Here { frame, .. } => return Ok(frame),
                Place::Missing(reason) | Place::Unknown(reason) if Instant::now() >= deadline => {
                    return Err(PluginError::timeout(reason));
                }
                Place::Missing(_) | Place::Unknown(_) => phases::spend(phases::FIND, sleep(PAUSE)).await,
            }
        }
    }

    /// Where a point of `frame` is in the window. Answers why not when something covers it there.
    pub async fn outwards(&self, frame: &str, point: Point, force: bool) -> Result<std::result::Result<Point, String>> {
        #[derive(Deserialize)]
        struct Returned {
            result: Aimed,
        }
        #[derive(Deserialize)]
        struct Aimed {
            value: std::result::Result<Point, String>,
        }
        let (mut frame, mut point) = (frame.to_owned(), point);
        loop {
            let outer = {
                let state = self.tab.state.borrow();
                state.frames.get(&frame).and_then(|frame| {
                    let parent = state.frames.get(frame.parent.as_ref()?)?;
                    Some((parent.context(World::Injected), frame.parent.clone()?, parent.session != frame.session))
                })
            };
            let Some((context, parent, is_foreign)) = outer else {
                let is_root = frame == self.root();
                return Ok(if is_root { Ok(point) } else { Err("the frame was detached".to_owned()) });
            };
            let owner = async {
                let context = context.ok_or_else(navigated_away)?;
                let function = "function (...given) { return __everytest.outwards(this, ...given); }";
                let arguments = json!([{ "value": point }, { "value": force }, { "value": is_foreign }]);
                let returned = self.tell_owner(&parent, context, &frame, function, arguments).await?;
                let returned: Returned = from_json(Some(&*returned))?;
                Ok::<_, PluginError>(returned.result.value)
            };
            match owner.await {
                Ok(Ok(outside)) => point = outside,
                Ok(Err(reason)) => return Ok(Err(reason)),
                // The documents changed in the meantime.
                Err(error) if error.code == ErrorCode::Internal => return Ok(Err(error.message)),
                Err(error) => return Err(error),
            }
            frame = parent;
        }
    }

    /// Calls `function` on the element of `parent` that shows `frame`, in the script context `world`.
    pub async fn tell_owner(
        &self,
        parent: &str,
        world: i64,
        frame: &str,
        function: &str,
        arguments: serde_json::Value,
    ) -> Result<Json> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Owner {
            backend_node_id: i64,
        }
        let owner = self.tab.send_to(parent, "DOM.getFrameOwner", json!({ "frameId": frame })).await?;
        let Owner { backend_node_id: node } = from_json(Some(&*owner))?;
        let owner = self.resolve(parent, node, world).await?;
        let call = json!({
            "functionDeclaration": function,
            "objectId": owner.object_id,
            "arguments": arguments,
            "awaitPromise": true,
            "returnByValue": true,
        });
        self.ticking(parent, self.tab.send_to(parent, "Runtime.callFunctionOn", call)).await
    }

    /// What `function` answers for the element of `parent` that shows `frame`.
    pub async fn ask_owner<T: DeserializeOwned>(&self, parent: &str, frame: &str, function: &str) -> Result<T> {
        #[derive(Deserialize)]
        struct Returned {
            result: Remote,
        }
        let world = self.context(parent, World::Injected).ok_or_else(navigated_away)?;
        let Returned { result } = from_json(Some(&*self.tell_owner(parent, world, frame, function, json!([])).await?))?;
        from_json(result.value.as_deref())
    }

    /// Where `target` leads right now, if anywhere: a frame, and what is left of the target there.
    pub async fn locate_now(&self, target: &RawValue) -> Option<(String, Box<RawValue>)> {
        match self.locate(target).await {
            Ok(Place::Here { frame, target }) => Some((frame, target)),
            _ => None,
        }
    }

    // --- the caller's own functions ---

    /// Runs the caller's own function in a frame. It is never repeated, as it may have effects.
    pub async fn evaluate(&self, frame: &str, call: &Call<'_>, deadline: Instant) -> Result<Json> {
        self.evaluate_with(frame, call, Vec::new(), deadline).await
    }

    async fn evaluate_with(&self, frame: &str, call: &Call<'_>, objects: Vec<String>, deadline: Instant) -> Result<Json> {
        let objects = objects.iter().chain(&call.handles).map(|object| json!({ "objectId": object }));
        let arguments = std::iter::once(json!({ "value": call.argument })).chain(objects).collect();
        self.run_kept(frame, call, arguments, deadline).await?.ok_or_else(navigated_away)
    }

    /// Like [`Self::evaluate`], and passes the elements of `scope` after the argument.
    pub async fn evaluate_on(&self, scope: &Elements<'_>, call: &Call<'_>, deadline: Instant) -> Result<Json> {
        let (frame, nodes) = self.nodes(scope, deadline).await?;
        let world = self.context(&frame, World::Page).ok_or_else(navigated_away)?;
        // All are asked for before the first answer comes.
        let resolved: Vec<_> = nodes.iter().map(|node| self.resolve(&frame, *node, world)).collect();
        let mut objects = Vec::new();
        for object in resolved {
            objects.push(object.await?.object_id);
        }
        let outcome = self.evaluate_with(&frame, call, objects, deadline).await;
        drop(self.tab.send_to(&frame, "Runtime.releaseObjectGroup", json!({ "objectGroup": GROUP })));
        outcome
    }

    /// Calls the function with the milliseconds left as its second argument, until it answers something. It waits
    /// inside the page, and starts over in the next document when the page navigates.
    pub async fn wait_for_function(&self, within: Option<&RawValue>, call: &Call<'_>, deadline: Instant) -> Result<Json> {
        loop {
            let frame = self.frame(within, deadline).await?;
            let left = milliseconds(deadline.saturating_duration_since(Instant::now()));
            let handles = call.handles.iter().map(|object| json!({ "objectId": object }));
            let arguments = [json!({ "value": call.argument }), json!({ "value": left })].into_iter().chain(handles).collect();
            match self.run_kept(&frame, call, arguments, deadline).await? {
                Some(answer) if answer.get() == "null" => return Err(PluginError::timeout("the condition did not come true")),
                Some(answer) => return Ok(answer),
                None => {}
            }
        }
    }

    /// Runs `function` where a page called the test from. A place that is gone needs no answer.
    pub async fn answer_call(&self, context: &str, function: &str, argument: &RawValue) -> Result<()> {
        let Some((session, context)) = context.split_once(' ') else { return Err(PluginError::invalid("no such context")) };
        let call = json!({
            "functionDeclaration": function, "arguments": [{ "value": argument }],
            "executionContextId": context.parse::<i64>().unwrap_or_default(),
        });
        match self.tab.cdp.send(Some(session), "Runtime.callFunctionOn", call).await {
            Err(error) if document_gone(&error.message) => Ok(()),
            outcome => outcome.map(drop),
        }
    }

    /// Lets the page forget an object that a call kept.
    pub fn release(&self, frame: Option<&str>, object: &str) {
        drop(self.tab.send_to(frame.unwrap_or(&self.tab.root), "Runtime.releaseObject", json!({ "objectId": object })));
    }

    /// Chooses the files at `paths` in a file input.
    pub async fn set_files(&self, scope: &Elements<'_>, paths: &[String], deadline: Instant) -> Result<()> {
        self.let_draw().await;
        let (frame, nodes) = self.nodes(scope, deadline).await?;
        for node in nodes {
            let files = json!({ "files": paths, "backendNodeId": node });
            self.tab.send_to(&frame, "DOM.setFileInputFiles", files).await?;
        }
        Ok(())
    }

    /// The browser's own numbers for elements, and their frame. Our script finds them in its own world; other worlds
    /// have other objects for the same elements, but these numbers mean the same everywhere.
    async fn nodes(&self, scope: &Elements<'_>, deadline: Instant) -> Result<(String, Vec<i64>)> {
        if let Some(node) = scope.node {
            return Ok((scope.frame.map_or_else(|| self.root(), str::to_owned), vec![node]));
        }
        let target = scope.target.unwrap_or(RawValue::NULL);
        let mut stay = first_stay(target);
        loop {
            let nodes = match self.locate(target).await? {
                Place::Here { frame, target } => {
                    let scope = Elements { target: Some(&target), ..*scope };
                    self.nodes_in(&frame, &scope, deadline, &mut stay).await?.map(|nodes| (frame, nodes))
                }
                Place::Missing(_) if scope.all => return Ok((self.root(), Vec::new())),
                Place::Missing(reason) | Place::Unknown(reason) if Instant::now() >= deadline => {
                    return Err(PluginError::timeout(reason));
                }
                Place::Missing(_) | Place::Unknown(_) => None,
            };
            match nodes {
                Some((frame, nodes)) => return Ok((frame, nodes.into_iter().map(|node| node.backend_node_id).collect())),
                None => sleep(PAUSE).await,
            }
        }
    }

    /// `None` when the document went away meanwhile.
    async fn nodes_in(
        &self,
        frame: &str,
        scope: &Elements<'_>,
        deadline: Instant,
        stay: &mut Option<Duration>,
    ) -> Result<Option<Vec<Node>>> {
        #[derive(Deserialize)]
        struct Found {
            result: Object,
        }
        #[derive(Deserialize)]
        struct Described {
            node: Node,
        }
        let Some(count) = self.stay_in::<u32>(frame, "find", &to_json(scope)?, deadline, stay).await? else { return Ok(None) };
        let Some(world) = self.context(frame, World::Injected) else { return Ok(None) };
        let found: Vec<_> = (0..count)
            .map(|index| {
                let call = json!({
                    "functionDeclaration": "(index) => __everytest.found[index]",
                    "executionContextId": world,
                    "arguments": [{ "value": index }],
                    "objectGroup": GROUP,
                });
                self.tab.send_to(frame, "Runtime.callFunctionOn", call)
            })
            .collect();
        let mut described = Vec::new();
        for reply in found {
            let Found { result } = from_json(Some(&*reply.await?))?;
            described.push(self.tab.send_to(frame, "DOM.describeNode", json!({ "objectId": result.object_id })));
        }
        let mut nodes = Vec::new();
        for reply in described {
            let Described { node } = from_json(Some(&*reply.await?))?;
            nodes.push(node);
        }
        Ok(Some(nodes))
    }

    fn context(&self, frame: &str, world: World) -> Option<i64> {
        self.tab.state.borrow().place(frame)?.context(world)
    }

    /// Waits for `reply`. In a page without scripts it moves our own script along meanwhile.
    async fn ticking<T>(&self, frame: &str, reply: impl Future<Output = T>) -> T {
        if !self.tab.is_scriptless() {
            return reply.await;
        }
        let mut reply = pin!(reply);
        let mut ticks = interval(TICK);
        loop {
            tokio::select! {
                biased;
                reply = &mut reply => return reply,
                _ = ticks.tick() => {
                    if let Some(context) = self.context(frame, World::Injected) {
                        let tick = json!({ "functionDeclaration": "() => __everytest.tick()", "executionContextId": context });
                        drop(self.tab.send_to(frame, "Runtime.callFunctionOn", tick));
                    }
                }
            }
        }
    }

    /// `None` when the document went away before the function answered.
    pub async fn run(
        &self,
        world: World,
        frame: &str,
        declaration: &str,
        arguments: serde_json::Value,
        deadline: Instant,
    ) -> Result<Option<Json>> {
        let returned = self.start(world, frame, declaration, &arguments, true, deadline).await?;
        Ok(returned.map(|remote| remote.value.unwrap_or_else(|| RawValue::NULL.to_owned())))
    }

    /// Runs the caller's function, whose answer may stay in the page. That it is `null` is said plainly.
    async fn run_kept(
        &self,
        frame: &str,
        call: &Call<'_>,
        arguments: Vec<serde_json::Value>,
        deadline: Instant,
    ) -> Result<Option<Json>> {
        self.has_run_script.store(true, Ordering::Relaxed);
        let arguments = arguments.into();
        // Node interrupts an Electron app in the middle of its own code, where a window that it opens is not one yet.
        let function = if self.tab.session == NODE {
            let function = &call.function;
            &format!("async function (...given) {{ await new Promise(setImmediate); return ({function}).apply(this, given); }}")
        } else {
            &call.function
        };
        if !call.keep {
            return self.run(World::Page, frame, function, arguments, deadline).await;
        }
        let Some(kept) = self.start(World::Page, frame, function, &arguments, false, deadline).await? else {
            return Ok(None);
        };
        if kept.subtype.as_deref() == Some("null") {
            return Ok(Some(RawValue::NULL.to_owned()));
        }
        to_json(&self.keep(frame, kept)).map(Some)
    }

    fn keep(&self, frame: &str, kept: Remote) -> Kept {
        Kept {
            is_undefined: kept.r#type == "undefined",
            is_element: kept.subtype.as_deref() == Some("node"),
            object: kept.object_id,
            value: kept.value,
            unserializable: kept.unserializable_value,
            shown: kept.description,
            frame: Some(frame.to_owned()).filter(|frame| *frame != self.tab.root),
        }
    }

    async fn start(
        &self,
        world: World,
        frame: &str,
        declaration: &str,
        arguments: &serde_json::Value,
        by_value: bool,
        deadline: Instant,
    ) -> Result<Option<Remote>> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Returned {
            result: Remote,
            exception_details: Option<ExceptionDetails>,
        }
        let is_ready = |state: &State| state.place(frame).is_none_or(|frame| frame.context(world).is_some());
        self.wait(deadline + GRACE, || "the page has no document to run in".into(), is_ready).await?;
        let Some(context) = self.context(frame, world) else { return Ok(None) };

        let reply = self.tab.send_to(
            frame,
            "Runtime.callFunctionOn",
            json!({
                "functionDeclaration": declaration,
                "executionContextId": context,
                "arguments": arguments,
                "awaitPromise": true,
                "returnByValue": by_value,
                "userGesture": true,
            }),
        );
        let reply = timeout_at(deadline + GRACE, self.ticking(frame, reply))
            .await
            .map_err(|_| PluginError::timeout("the page stopped responding"))?;
        match reply {
            Ok(reply) => {
                let returned: Returned = from_json(Some(&*reply))?;
                match returned.exception_details {
                    Some(exception) => Err(PluginError::internal(exception.describe())),
                    None => Ok(Some(returned.result)),
                }
            }
            Err(error) if error.code == ErrorCode::Internal && document_gone(&error.message) => {
                self.tab.state.send_if_modified(|state| state.place_mut(frame).is_some_and(|frame| frame.forget(context)));
                Ok(None)
            }
            Err(error) => Err(error),
        }
    }
}

fn parse<'a, T: Deserialize<'a>>(value: &'a RawValue) -> Result<T> {
    serde_json::from_str(value.get()).map_err(|error| PluginError::invalid(format!("invalid target: {error}")))
}

/// How long to wait in the frame that `target` leads to, before looking again. Nothing in the main one, which stays.
fn first_stay(target: &RawValue) -> Option<Duration> {
    target.get().contains(r#""kind":"frame""#).then_some(STAYS[0])
}

/// What is left for the page. Cut to whole milliseconds, it would give up before its time.
fn milliseconds(left: Duration) -> u64 {
    u64::try_from(left.as_nanos().div_ceil(1_000_000)).unwrap_or(u64::MAX)
}

fn navigated_away() -> PluginError {
    PluginError::internal("the page navigated away while the script was running")
}

fn document_gone(message: &str) -> bool {
    ["Execution context was destroyed", "Cannot find context", "Inspected target navigated or closed", SESSION_GONE]
        .iter()
        .any(|gone| message.contains(gone))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_gets_all_of_its_time() {
        assert_eq!(milliseconds(Duration::from_micros(899_200)), 900);
        assert_eq!(milliseconds(Duration::from_millis(900)), 900);
        assert_eq!(milliseconds(Duration::ZERO), 0);
    }
}
