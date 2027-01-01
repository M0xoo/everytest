//! Options of plugins that are secret: `{ secret: 'NAME' }` stands for a value that nobody writes down.
//!
//! The value is put in right before a plugin is opened, so that no trace, report or question ever has it.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, RwLock},
    time::Duration,
};

use everytest_protocol::{
    Method, SessionId,
    connection::Target,
    from_json,
    secrets::{GET, KIND, Wanted},
};
use serde_json::{Map, Value};
use tokio::{runtime::Handle, sync::Mutex, time::timeout};

use crate::{
    Error, Result,
    plugin::{Plugin, content, is_ours, locate},
    report::Chosen,
    trust::{self, Named},
};

/// It may have to ask somebody for a password or a finger.
const PATIENCE: Duration = Duration::from_secs(60);

/// The plugin that the config names. It only starts when a secret is wanted.
struct Keeper {
    chosen: Chosen,
    root: PathBuf,
    program: PathBuf,
    /// Lives longer than the worker that asks first.
    runtime: Handle,
    asked: Mutex<Asked>,
}

#[derive(Default)]
struct Asked {
    plugin: Option<(Plugin, SessionId)>,
    known: HashMap<String, String>,
}

/// Plugins are opened where nobody knows of a run, and there is one run at a time.
static KEEPER: RwLock<Option<Arc<Keeper>>> = RwLock::new(None);

/// Takes the plugin that knows the secrets of this run, once the user agreed to it. `by` is the config.
pub fn keep(chosen: Option<Chosen>, by: &Path, root: &Path, goes_by_lock: bool) -> Result<()> {
    let keeper = match chosen {
        Some(chosen) => {
            let name = &chosen.name;
            let missing = || Error::Setup(format!("there is no plugin \"{name}\" for secrets"));
            let program = locate(name, root).ok_or_else(missing)?;
            if !is_ours(&program) {
                let content = content(name, root, &program).map_err(Error::io(format!("cannot read {}", program.display())))?;
                let named = Named { name, content: &content, by };
                trust::check(&named, goes_by_lock)?;
                if !goes_by_lock {
                    trust::lock(&named, None)?;
                }
            }
            let (root, runtime) = (root.to_owned(), Handle::current());
            Some(Arc::new(Keeper { chosen, root, program, runtime, asked: Mutex::default() }))
        }
        None => None,
    };
    *KEEPER.write().unwrap() = keeper;
    Ok(())
}

impl Keeper {
    async fn get(&self, name: &str) -> std::result::Result<String, String> {
        let mut asked = self.asked.lock().await;
        if let Some(known) = asked.known.get(name) {
            return Ok(known.clone());
        }
        if asked.plugin.is_none() {
            asked.plugin = Some(self.start().await?);
        }
        let Some((plugin, session)) = &asked.plugin else { return Err("it did not start".to_owned()) };
        let answer = plugin.ask(Method::Call, Some(*session), Some(GET), &Wanted { name: name.to_owned() }).await;
        let value: Option<String> = answer.and_then(|answer| from_json(answer.as_deref())).map_err(|error| error.message)?;
        let value = value.ok_or_else(|| "it has none by this name".to_owned())?;
        asked.known.insert(name.to_owned(), value.clone());
        Ok(value)
    }

    async fn start(&self) -> std::result::Result<(Plugin, SessionId), String> {
        let plugin = Plugin::start(&self.program, &self.chosen.name).await.map_err(|error| error.to_string())?;
        if !plugin.manifest.kinds.iter().any(|kind| kind == KIND) {
            return Err(format!("its `kinds` do not have \"{KIND}\""));
        }
        plugin.manifest.accepts(self.chosen.options.keys()).map_err(|error| error.message)?;
        let target = Target { directory: self.root.clone(), options: self.chosen.options.clone() };
        let (session, _) = plugin.open(&target).await.map_err(|error| error.message)?;
        Ok((plugin, session))
    }
}

/// The name in `{ "secret": "NAME" }`.
fn wanted(value: &Value) -> Option<&str> {
    let fields = value.as_object().filter(|fields| fields.len() == 1)?;
    fields.get("secret")?.as_str()
}

fn names(value: &Value, found: &mut Vec<String>) {
    match value {
        Value::Object(fields) => match wanted(value) {
            Some(name) => found.push(name.to_owned()),
            None => fields.values().for_each(|value| names(value, found)),
        },
        Value::Array(items) => items.iter().for_each(|value| names(value, found)),
        _ => {}
    }
}

fn put(value: &mut Value, known: &HashMap<String, String>) {
    if let Some(secret) = wanted(value).and_then(|name| known.get(name)) {
        *value = Value::String(secret.clone());
        return;
    }
    match value {
        Value::Object(fields) => fields.values_mut().for_each(|value| put(value, known)),
        Value::Array(items) => items.iter_mut().for_each(|value| put(value, known)),
        _ => {}
    }
}

/// Puts the values in the place of the names. Each goes to `hide` before anyone else has it.
///
/// Without a plugin for secrets, a name is that of a variable in `env`.
pub async fn fill(
    options: &mut Map<String, Value>,
    env: &HashMap<String, String>,
    hide: impl Fn(&str),
) -> std::result::Result<(), String> {
    let mut wanted = Vec::new();
    options.values().for_each(|value| names(value, &mut wanted));
    let mut known = HashMap::new();
    for name in wanted {
        let keeper = KEEPER.read().unwrap().clone();
        let value = match keeper {
            Some(keeper) => {
                let (runtime, asked) = (keeper.runtime.clone(), name.clone());
                let answer = runtime.spawn(async move { timeout(PATIENCE, keeper.get(&asked)).await });
                let answer = answer.await.map_err(|error| error.to_string())?;
                let answer = answer.unwrap_or_else(|_| Err(format!("no answer in {} s", PATIENCE.as_secs())));
                answer.map_err(|problem| format!("cannot get the secret \"{name}\": {problem}"))?
            }
            None => {
                let missing = || format!("there is no secret \"{name}\": it is no variable of the environment");
                env.get(&name).cloned().ok_or_else(missing)?
            }
        };
        hide(&value);
        known.insert(name, value);
    }
    options.values_mut().for_each(|value| put(value, &known));
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[tokio::test]
    async fn puts_in_what_is_secret_and_nothing_else() {
        let mut options =
            json!({ "user": "me", "secret": "kept", "in": [{ "secret": "TOKEN" }], "not": { "secret": "TOKEN", "x": 1 } });
        let hidden = std::sync::Mutex::new(Vec::new());
        let env = HashMap::from([("TOKEN".to_owned(), "abc-123".to_owned())]);
        fill(options.as_object_mut().unwrap(), &env, |value| hidden.lock().unwrap().push(value.to_owned())).await.unwrap();
        assert_eq!(options, json!({ "user": "me", "secret": "kept", "in": ["abc-123"], "not": { "secret": "TOKEN", "x": 1 } }));
        assert_eq!(*hidden.lock().unwrap(), ["abc-123"]);
        let mut options = json!({ "password": { "secret": "OTHER" } });
        let problem = fill(options.as_object_mut().unwrap(), &env, |_| {}).await.unwrap_err();
        assert_eq!(problem, "there is no secret \"OTHER\": it is no variable of the environment");
    }
}
