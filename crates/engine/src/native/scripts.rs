//! What tests put into a page: scripts, styles, content and files.

use std::{fs, rc::Rc};

use serde_json::json;

use super::{
    World,
    browser::{Page, Params, argument, failed, in_page, params},
    events::Handle,
    request::read_file,
    steps::record,
    value::{Flow, Stop, Value},
    values::{pack, unpack},
    web::{self, Bytes},
};

/// What a page does as a whole.
pub const METHODS: &[&str] = &["addInitScript", "screenshot"];
/// What each of its frames can do.
pub const IN_FRAMES: &[&str] = &["addScriptTag", "addStyleTag", "setContent", "waitForFunction"];

const INSERT_TAG: &str = "({ kind, url, text, type }) => new Promise((resolve, reject) => {
    const tag = document.createElement(kind === 'style' && url ? 'link' : kind);
    if (url) Object.assign(tag, kind === 'style' ? { rel: 'stylesheet', href: url } : { src: url });
    else tag.append(text);
    if (type) tag.type = type;
    tag.onload = () => resolve();
    tag.onerror = () => reject(new Error(`could not load ${url ?? 'it'}`));
    document.head.append(tag);
    if (!url) resolve();
})";
const REPLACE_CONTENT: &str = "(html) => {
    window.stop();
    document.open();
    document.write(html);
    document.close();
}";
const EXPECT_MULTIPLE: &str = "(input) => {
    if (!input.multiple && !input.webkitdirectory) throw new Error('Non-multiple file input can only accept single file');
}";
const CHOOSE_FILES: &str = "(input, files) => {
    if (input.nodeName !== 'INPUT' || input.type !== 'file') throw new Error('Node is not an HTMLInputElement of type file');
    const transfer = new DataTransfer();
    for (const { name, type, content } of files) {
        transfer.items.add(new File([Uint8Array.from(atob(content), (c) => c.charCodeAt(0))], name, { type }));
    }
    input.files = transfer.files;
    input.dispatchEvent(new Event('input', { bubbles: true, composed: true }));
    input.dispatchEvent(new Event('change', { bubbles: true }));
}";

/// JavaScript of ours that runs in the page with the test's `argument`.
fn own(code: &str, given: &str) -> Flow<serde_json::Value> {
    Ok(in_page(&Value::InPage(code.into()), given)?.into())
}

/// JavaScript that calls `function` until it answers with something, or `null` when the time is over.
fn until(function: &Value, polling: &Value) -> Flow<String> {
    let code = match function {
        Value::InPage(source) => format!("({source}\n)(argument)"),
        Value::Text(expression) => format!("({expression}\n)"),
        _ => return Err(Stop::gap("giving the page a function that is not written right there")),
    };
    let pause = match polling.as_number() {
        Some(pause) => format!("setTimeout(resolve, {pause})"),
        None => "{ requestAnimationFrame(resolve); setTimeout(resolve, 100); }".to_owned(),
    };
    let values = include_str!("values.js");
    Ok(format!(
        "async (packed, left) => {{ {values}
            const argument = unpack(packed);
            const end = performance.now() + left;
            for (;;) {{
                const value = await {code};
                if (value) return pack(value);
                if (performance.now() >= end) return null;
                await new Promise((resolve) => {pause});
            }}
        }}"
    ))
}

/// The source of a script that is to run in every new document.
pub fn init_script(world: &World, script: &Value, given: &Value) -> Flow<String> {
    match script {
        Value::InPage(_) => Ok(format!("({})({})", in_page(script, "argument")?, pack(given))),
        Value::Text(source) => Ok(source.to_string()),
        Value::Object(_) => match (script.field("path"), script.field("content")) {
            (Value::Text(path), _) => Ok(String::from_utf8_lossy(&read_file(world, &path)?).into_owned()),
            (_, Value::Text(content)) => Ok(content.to_string()),
            _ => Err(Stop::error("addInitScript() needs a path or a content")),
        },
        _ => Err(Stop::gap("addInitScript() with a function that is not written right there")),
    }
}

/// Does what one of [`METHODS`] asks for.
pub async fn call(page: &Rc<Page>, world: &Rc<World>, method: &str, arguments: &[Value]) -> Flow<Value> {
    let (first, second) = (argument(arguments, 0), argument(arguments, 1));
    let title = || format!("page.{method}()");
    match method {
        "addInitScript" => {
            let source = init_script(world, &first, &second)?;
            page.step(world, title, "add_init_script", params([("source", source.into())]), None).await?;
        }
        _ => {
            let known = ["path", "fullPage", "timeout", "animations", "caret", "type"];
            if let Value::Object(given) = &first
                && let Some(name) = given.fields.borrow().keys().find(|name| !known.contains(&&***name))
            {
                return Err(Stop::gap(format_args!("the option \"{name}\" of page.screenshot()")));
            }
            let asked = params([("fullPage", first.field("fullPage").is_true().into())]);
            let image = page.step(world, title, "screenshot", asked, None).await?;
            let image = unpack(image.as_ref());
            let image = web::from_base64(image.field("data").as_text().map_or("", |data| data));
            if let Some(path) = first.field("path").as_text() {
                let path = world.directory.join(&**path);
                let saved = path.parent().map_or(Ok(()), fs::create_dir_all).and_then(|()| fs::write(&path, &image));
                saved.map_err(|error| Stop::error(format!("page.screenshot(): cannot write {}: {error}", path.display())))?;
            }
            return Ok(Bytes::value(image));
        }
    }
    Ok(Value::Undefined)
}

/// Does what one of [`IN_FRAMES`] asks for, in the frame that `within` adds to a request.
pub async fn call_in_frame(
    page: &Rc<Page>,
    world: &Rc<World>,
    kind: &str,
    within: impl Fn(Params) -> Params,
    method: &str,
    arguments: &[Value],
) -> Flow<Value> {
    let (first, second) = (argument(arguments, 0), argument(arguments, 1));
    let title = || format!("{kind}.{method}()");
    match method {
        "addScriptTag" | "addStyleTag" => {
            let [url, path, content, kind] = ["url", "path", "content", "type"].map(|name| first.field(name));
            let text = match path.as_text() {
                Some(path) => String::from_utf8_lossy(&read_file(world, path)?).into_owned().into(),
                None => content,
            };
            let tag = if method == "addStyleTag" { "style" } else { "script" };
            let fields = [("kind", tag.into()), ("url", url), ("text", text), ("type", kind)];
            let tag = Value::object(fields.into_iter().map(|(name, value)| (name.into(), value)).collect());
            let asked = params([("function", own(INSERT_TAG, "argument")?), ("argument", pack(&tag))]);
            page.step(world, title, "evaluate", within(asked), None).await?;
        }
        "setContent" => {
            let limit = second.field("timeout").as_number().or(page.navigation_timeout.get());
            let until = second.field("waitUntil").to_json().unwrap_or_else(|| "load".into());
            let work = async {
                let asked = params([("function", own(REPLACE_CONTENT, "argument")?), ("argument", pack(&first))]);
                page.ask(world, "evaluate", within(asked), limit).await.map_err(|error| failed(&title(), &error))?;
                if until != "commit" {
                    let loaded = page.ask(world, "wait_for_load", within(params([("until", until)])), limit).await;
                    loaded.map_err(|error| failed(&title(), &error))?;
                }
                Ok(())
            };
            record(world, title, "call", work).await?;
        }
        _ => {
            let options = argument(arguments, 2);
            let limit = options.field("timeout").as_number().or(page.action_timeout.get());
            let function = until(&first, &options.field("polling"))?;
            let asked = params([("function", function.into()), ("argument", pack(&second))]);
            let value = unpack(page.step(world, title, "wait_for_function", within(asked), limit).await?.as_ref());
            return Ok(Value::Host(Rc::new(Handle(value))));
        }
    }
    Ok(Value::Undefined)
}

impl Page {
    /// Chooses files in the input at `place`: a target, or a node the page told about.
    pub async fn set_files(
        self: &Rc<Self>,
        world: &World,
        title: &str,
        place: Params,
        files: &Value,
        limit: Option<f64>,
    ) -> Flow<()> {
        let files = match files {
            Value::List(files) => files.borrow().clone(),
            file => vec![file.clone()],
        };
        let paths: Vec<_> = files.iter().filter_map(Value::as_text).collect();
        if !paths.is_empty() && paths.len() < files.len() {
            return Err(Stop::error("File paths cannot be mixed with buffers"));
        }
        let with = |fields: Params| place.clone().into_iter().chain(fields).collect::<Params>();
        let limit = limit.or(self.action_timeout.get());
        let work = async {
            let ask = async |action: &str, fields: Params| {
                let reply = self.ask(world, action, with(fields), limit).await;
                reply.map(drop).map_err(|error| failed(title, &error))
            };
            if files.len() > 1 {
                ask("evaluate", params([("function", own(EXPECT_MULTIPLE, "elements[0]")?)])).await?;
            }
            if !paths.is_empty() {
                let paths: Vec<_> = paths.iter().map(|path| world.directory.join(&***path)).collect();
                if let Some(missing) = paths.iter().find(|path| !path.exists()) {
                    return Err(Stop::error(format!("{title}: there is no file {}", missing.display())));
                }
                return ask("set_files", params([("paths", json!(paths))])).await;
            }
            let content = |file: &Value| match file.field("buffer").as_host::<Bytes>() {
                Some(content) => Ok(json!({
                    "name": file.field("name").to_text(), "type": file.field("mimeType").to_text(),
                    "content": web::to_base64(&content.0),
                })),
                None => Err(Stop::error(format!("{title}: a file needs a path, or a name, a mimeType and a buffer"))),
            };
            let content = files.iter().map(content).collect::<Flow<Vec<_>>>()?;
            let given = pack(&Value::from_json(&content.into()));
            ask("evaluate", params([("function", own(CHOOSE_FILES, "elements[0], argument")?), ("argument", given)])).await
        };
        record(world, || title.to_owned(), "call", work).await
    }
}
