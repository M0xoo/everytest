//! Runs scripts in the documents of a tab, and finds the frame that a target names.

use std::time::Duration;

use everytest_plugin_sdk::{ErrorCode, Json, PluginError, Result, from_json, to_json};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{json, value::RawValue};
use tokio::time::{Instant, sleep, timeout_at};

use crate::{
    input::Point,
    page::Page,
    tab::{ExceptionDetails, State, World},
};

const GROUP: &str = "elements";
/// How long the page may overrun its own deadline before we stop listening to it.
const GRACE: Duration = Duration::from_millis(500);
/// How long to wait before looking again for something in more than one document.
const PAUSE: Duration = Duration::from_millis(20);
/// Finds nothing in any document.
const NOTHING: &str = r#"[{"kind":"nothing"}]"#;

/// Elements to run something on.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct Elements<'a> {
    #[serde(borrow)]
    pub target: Option<&'a RawValue>,
    /// Everything that matches, instead of the one that must.
    #[serde(default)]
    all: bool,
    /// The field, when `target` is its label.
    #[serde(default)]
    control: bool,
    /// An element of `frame` that an event told about, instead of `target`.
    #[serde(skip_serializing)]
    pub node: Option<i64>,
    #[serde(borrow, skip_serializing)]
    frame: Option<&'a str>,
}

/// Where a target leads: a frame, and what to find in it.
enum Place {
    Here { frame: String, target: Box<RawValue> },
    /// The frame is not there yet, and why.
    Missing(String),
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

/// What the injected script answers.
#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Outcome {
    Ok(Json),
    Timeout(String),
    Invalid(String),
}

impl Page {
    /// The id of the main frame.
    pub fn root(&self) -> String {
        self.tab.state.borrow().root.clone()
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
        loop {
            let missing = match self.locate(target).await? {
                Place::Here { frame, target } => {
                    match self.inject_in(&frame, function, &to_json(&argument(&target))?, deadline).await? {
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
                _ => sleep(PAUSE).await,
            }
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
        let left = deadline.saturating_duration_since(Instant::now()).as_millis() as u64;
        let arguments = json!([{ "value": function }, { "value": argument }, { "value": left }]);
        let declaration = "(name, argument, timeout) => __everytest.run(name, argument, timeout)";
        let Some(result) = self.run(World::Injected, frame, declaration, arguments, deadline).await? else { return Ok(None) };
        match from_json(Some(&*result))? {
            Outcome::Ok(value) => from_json(Some(&*value)).map(Some),
            Outcome::Timeout(message) => Err(PluginError::timeout(message)),
            Outcome::Invalid(message) => Err(PluginError::invalid(message)),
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
        }
        let mut frame = self.root();
        // Most targets stay in the main frame.
        if !target.get().contains(r#""kind":"frame""#) {
            return Ok(Place::Here { frame, target: target.to_owned() });
        }
        let parts: Vec<&RawValue> = parse(target)?;
        let mut rest = parts.as_slice();
        for (at, part) in parts.iter().enumerate() {
            // A selector may contain parts of its own that say `frame`.
            let Ok(Part { kind: "frame", id }) = serde_json::from_str(part.get()) else { continue };
            let owner = to_json(&rest[..at - (parts.len() - rest.len())])?;
            rest = &parts[at + 1..];
            if let Some(id) = id {
                id.clone_into(&mut frame);
                if !self.tab.state.borrow().frames.contains_key(&frame) {
                    return Err(PluginError::closed("the frame was detached"));
                }
                continue;
            }
            let scope = Elements { target: Some(&owner), all: false, control: false, node: None, frame: None };
            let found = match self.nodes_in(&frame, &scope, Instant::now()).await {
                Err(error) if error.code == ErrorCode::Timeout => return Ok(Place::Missing("no frame matches".to_owned())),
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
        Ok(Place::Here { frame, target: to_json(rest)? })
    }

    /// The frame that `within` leads to, or the main one.
    pub async fn frame(&self, within: Option<&RawValue>, deadline: Instant) -> Result<String> {
        let Some(within) = within else { return Ok(self.root()) };
        loop {
            match self.locate(within).await? {
                Place::Here { frame, .. } => return Ok(frame),
                Place::Missing(reason) if Instant::now() >= deadline => return Err(PluginError::timeout(reason)),
                Place::Missing(_) => sleep(PAUSE).await,
            }
        }
    }

    /// Where a point of `frame` is in the window. Answers why not when something covers it there.
    pub async fn outwards(&self, frame: &str, point: Point, force: bool) -> Result<std::result::Result<Point, String>> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Owner {
            backend_node_id: i64,
        }
        #[derive(Deserialize)]
        struct Resolved {
            object: Object,
        }
        #[derive(Deserialize)]
        struct Returned {
            result: Remote,
        }
        #[derive(Deserialize)]
        struct Remote {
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
                let owner = self.tab.send_to(&parent, "DOM.getFrameOwner", json!({ "frameId": frame })).await?;
                let Owner { backend_node_id: node } = from_json(Some(&*owner))?;
                let node = json!({ "backendNodeId": node, "executionContextId": context, "objectGroup": GROUP });
                let resolved: Resolved = from_json(Some(&*self.tab.send_to(&parent, "DOM.resolveNode", node).await?))?;
                let call = json!({
                    "functionDeclaration": "function (...given) { return __everytest.outwards(this, ...given); }",
                    "objectId": resolved.object.object_id,
                    "arguments": [{ "value": point }, { "value": force }, { "value": is_foreign }],
                    "awaitPromise": true,
                    "returnByValue": true,
                });
                let returned: Returned = from_json(Some(&*self.tab.send_to(&parent, "Runtime.callFunctionOn", call).await?))?;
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

    // --- the caller's own functions ---

    /// Runs the caller's own function in a frame. It is never repeated, as it may have effects.
    pub async fn evaluate(&self, frame: &str, function: &str, argument: &RawValue, deadline: Instant) -> Result<Json> {
        self.run(World::Page, frame, function, json!([{ "value": argument }]), deadline).await?.ok_or_else(navigated_away)
    }

    /// Like [`Self::evaluate`], and passes the elements of `scope` after the argument.
    pub async fn evaluate_on(
        &self,
        scope: &Elements<'_>,
        function: &str,
        argument: &RawValue,
        deadline: Instant,
    ) -> Result<Json> {
        #[derive(Deserialize)]
        struct Resolved {
            object: Object,
        }
        let (frame, nodes) = self.nodes(scope, deadline).await?;
        let world = self.context(&frame, World::Page).ok_or_else(navigated_away)?;
        let resolved: Vec<_> = nodes
            .iter()
            .map(|node| {
                let node = json!({ "backendNodeId": node, "executionContextId": world, "objectGroup": GROUP });
                self.tab.send_to(&frame, "DOM.resolveNode", node)
            })
            .collect();
        let mut arguments = vec![json!({ "value": argument })];
        for reply in resolved {
            let Resolved { object } = from_json(Some(&*reply.await?))?;
            arguments.push(json!({ "objectId": object.object_id }));
        }
        let outcome = self.run(World::Page, &frame, function, json!(arguments), deadline).await;
        drop(self.tab.send_to(&frame, "Runtime.releaseObjectGroup", json!({ "objectGroup": GROUP })));
        outcome?.ok_or_else(navigated_away)
    }

    /// Calls `function` with the milliseconds left as its second argument, until it answers something. It waits
    /// inside the page, and starts over in the next document when the page navigates.
    pub async fn wait_for_function(
        &self,
        within: Option<&RawValue>,
        function: &str,
        argument: &RawValue,
        deadline: Instant,
    ) -> Result<Json> {
        loop {
            let frame = self.frame(within, deadline).await?;
            let left = deadline.saturating_duration_since(Instant::now()).as_millis() as u64;
            let arguments = json!([{ "value": argument }, { "value": left }]);
            match self.run(World::Page, &frame, function, arguments, deadline).await? {
                Some(answer) if answer.get() == "null" => return Err(PluginError::timeout("the condition did not come true")),
                Some(answer) => return Ok(answer),
                None => {}
            }
        }
    }

    /// Chooses the files at `paths` in a file input.
    pub async fn set_files(&self, scope: &Elements<'_>, paths: &[String], deadline: Instant) -> Result<()> {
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
        loop {
            let nodes = match self.locate(target).await? {
                Place::Here { frame, target } => {
                    let scope = Elements { target: Some(&target), ..*scope };
                    self.nodes_in(&frame, &scope, deadline).await?.map(|nodes| (frame, nodes))
                }
                Place::Missing(_) if scope.all => return Ok((self.root(), Vec::new())),
                Place::Missing(reason) if Instant::now() >= deadline => return Err(PluginError::timeout(reason)),
                Place::Missing(_) => None,
            };
            match nodes {
                Some((frame, nodes)) => return Ok((frame, nodes.into_iter().map(|node| node.backend_node_id).collect())),
                None => sleep(PAUSE).await,
            }
        }
    }

    /// `None` when the document went away meanwhile.
    async fn nodes_in(&self, frame: &str, scope: &Elements<'_>, deadline: Instant) -> Result<Option<Vec<Node>>> {
        #[derive(Deserialize)]
        struct Found {
            result: Object,
        }
        #[derive(Deserialize)]
        struct Described {
            node: Node,
        }
        let Some(count) = self.inject_in::<u32>(frame, "find", &to_json(scope)?, deadline).await? else { return Ok(None) };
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
        self.tab.state.borrow().frames.get(frame)?.context(world)
    }

    /// `None` when the document went away before the function answered.
    async fn run(
        &self,
        world: World,
        frame: &str,
        declaration: &str,
        arguments: serde_json::Value,
        deadline: Instant,
    ) -> Result<Option<Json>> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Returned {
            result: Remote,
            exception_details: Option<ExceptionDetails>,
        }
        #[derive(Deserialize)]
        struct Remote {
            value: Option<Json>,
        }
        let is_ready = |state: &State| state.frames.get(frame).is_none_or(|frame| frame.context(world).is_some());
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
                "returnByValue": true,
                "userGesture": true,
            }),
        );
        let reply = timeout_at(deadline + GRACE, reply).await.map_err(|_| PluginError::timeout("the page stopped responding"))?;
        match reply {
            Ok(reply) => {
                let returned: Returned = from_json(Some(&*reply))?;
                match returned.exception_details {
                    Some(exception) => Err(PluginError::internal(exception.describe())),
                    None => Ok(Some(returned.result.value.unwrap_or_else(|| RawValue::NULL.to_owned()))),
                }
            }
            Err(error) if error.code == ErrorCode::Internal && document_gone(&error.message) => {
                self.tab
                    .state
                    .send_if_modified(|state| state.frames.get_mut(frame).is_some_and(|frame| frame.forget(context)));
                Ok(None)
            }
            Err(error) => Err(error),
        }
    }
}

fn parse<'a, T: Deserialize<'a>>(value: &'a RawValue) -> Result<T> {
    serde_json::from_str(value.get()).map_err(|error| PluginError::invalid(format!("invalid target: {error}")))
}

fn navigated_away() -> PluginError {
    PluginError::internal("the page navigated away while the script was running")
}

fn document_gone(message: &str) -> bool {
    ["Execution context was destroyed", "Cannot find context", "Inspected target navigated or closed", "Session with given id"]
        .iter()
        .any(|gone| message.contains(gone))
}
