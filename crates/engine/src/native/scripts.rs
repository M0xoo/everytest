//! What tests put into a page: scripts, styles, content and files.

use std::{borrow::Cow, fs, path::Path, rc::Rc};

use everytest_protocol::Json;
use serde::Deserialize;
use serde_json::json;

use super::{
    World,
    browser::{Page, Params, argument, failed, params},
    handles::{JsHandle, PageCall, in_page},
    request::read_file,
    snapshots,
    steps::record,
    value::{Fields, Flow, Stop, Value},
    values::pack,
    web::{self, Bytes},
};

/// What a page does as a whole.
pub const METHODS: &[&str] = &["addInitScript", "pdf", "screenshot"];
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
fn own(world: &World, code: &str, given: &str, argument: Value) -> Flow<Params> {
    PageCall::new(&Value::InPage(code.into()), given, argument).params(world)
}

/// The source of a script that is to run in every new document.
pub fn init_script(world: &World, script: &Value, given: &Value) -> Flow<String> {
    match script {
        Value::InPage(_) | Value::Function(_) => Ok(format!("({})({})", in_page(world, script)?, pack(given))),
        Value::Text(source) => Ok(source.to_string()),
        Value::Object(_) => match (script.field("path"), script.field("content")) {
            (Value::Text(path), _) => Ok(String::from_utf8_lossy(&read_file(world, &path)?).into_owned()),
            (_, Value::Text(content)) => Ok(content.to_string()),
            _ => Err(Stop::error("addInitScript() needs a path or a content")),
        },
        _ => Err(Stop::gap("addInitScript() with this kind of script")),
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
        "pdf" => {
            let path = first.field("path").as_text().map(|path| world.directory.join(&**path));
            let printed = page.step(world, title, "pdf", paper(&first)?, first.field("timeout").as_number()).await?;
            let printed = picture_in(printed.as_ref());
            save(path.as_deref(), &printed).map_err(|error| Stop::error(format!("page.pdf(): {error}")))?;
            return Ok(Bytes::value(printed));
        }
        _ => {
            return screenshot(page, world, title, None, &first).await;
        }
    }
    Ok(Value::Undefined)
}

/// The picture in the plugin's answer.
pub fn picture_in(reply: Option<&Json>) -> Vec<u8> {
    #[derive(Deserialize)]
    struct Taken<'a> {
        #[serde(borrow)]
        data: Cow<'a, str>,
    }
    let taken = reply.and_then(|reply| serde_json::from_str::<Taken>(reply.get()).ok());
    web::from_base64(&taken.map_or_else(Cow::default, |taken| taken.data))
}

fn save(path: Option<&Path>, content: &[u8]) -> Result<(), String> {
    let Some(path) = path else { return Ok(()) };
    let saved = path.parent().map_or(Ok(()), fs::create_dir_all).and_then(|()| fs::write(path, content));
    saved.map_err(|error| format!("cannot write {}: {error}", path.display()))
}

/// Inches of a length such as `2cm`, or of pixels.
fn inches(length: &Value) -> Flow<Option<f64>> {
    const UNITS: &[(&str, f64)] = &[("px", 1.0), ("in", 96.0), ("cm", 37.8), ("mm", 3.78)];
    let pixels = match length {
        Value::Undefined | Value::Null => return Ok(None),
        Value::Number(pixels) => *pixels,
        other => {
            let text = other.to_text().to_lowercase();
            let unit = UNITS.iter().find_map(|(unit, size)| Some((text.strip_suffix(unit)?, *size)));
            let (number, size) = unit.unwrap_or((&text, 1.0));
            let number: Result<f64, _> = number.trim().parse();
            number.map_err(|_| Stop::error(format!("Failed to parse parameter value: {text}")))? * size
        }
    };
    Ok(Some(pixels / 96.0))
}

/// What the browser needs to know to print what `page.pdf()` asks for.
fn paper(given: &Value) -> Flow<Params> {
    const FORMATS: &[(&str, f64, f64)] = &[
        ("letter", 8.5, 11.0),
        ("legal", 8.5, 14.0),
        ("tabloid", 11.0, 17.0),
        ("ledger", 17.0, 11.0),
        ("a0", 33.1, 46.8),
        ("a1", 23.4, 33.1),
        ("a2", 16.54, 23.4),
        ("a3", 11.7, 16.54),
        ("a4", 8.27, 11.7),
        ("a5", 5.83, 8.27),
        ("a6", 4.13, 5.83),
    ];
    let format = given.field("format");
    let (mut width, mut height) = (8.5, 11.0);
    if let Some(name) = format.as_text() {
        let known = FORMATS.iter().find(|(known, ..)| name.eq_ignore_ascii_case(known));
        (_, width, height) = *known.ok_or_else(|| Stop::error(format!("page.pdf(): Unknown paper format: {name}")))?;
    } else {
        width = inches(&given.field("width"))?.unwrap_or(width);
        height = inches(&given.field("height"))?.unwrap_or(height);
    }
    let margin = given.field("margin");
    let mut asked = params([("paperWidth", width.into()), ("paperHeight", height.into())]);
    for (side, name) in [("top", "marginTop"), ("bottom", "marginBottom"), ("left", "marginLeft"), ("right", "marginRight")] {
        asked.insert(name.to_owned(), inches(&margin.field(side))?.unwrap_or(0.0).into());
    }
    for (option, name) in [
        ("landscape", "landscape"),
        ("displayHeaderFooter", "displayHeaderFooter"),
        ("headerTemplate", "headerTemplate"),
        ("footerTemplate", "footerTemplate"),
        ("printBackground", "printBackground"),
        ("scale", "scale"),
        ("pageRanges", "pageRanges"),
        ("preferCSSPageSize", "preferCSSPageSize"),
        ("tagged", "generateTaggedPDF"),
        ("outline", "generateDocumentOutline"),
    ] {
        asked.extend(given.field(option).to_json().map(|value| (name.to_owned(), value)));
    }
    Ok(params([("paper", asked.into())]))
}

/// Takes a picture of the page, or of what `target` finds.
pub async fn screenshot(
    page: &Rc<Page>,
    world: &World,
    title: impl Fn() -> String,
    target: Option<serde_json::Value>,
    given: &Value,
) -> Flow<Value> {
    let options = match given {
        Value::Object(given) => given.fields.borrow().clone(),
        _ => Fields::default(),
    };
    let path = options.get("path").and_then(Value::as_text).map(|path| world.directory.join(&**path));
    let mut asked = snapshots::picture(world, &options, &[])?;
    if let Some(format) = path.as_ref().and_then(|path| path.extension()).filter(|_| !asked.contains_key("type")) {
        let format = if format == "jpg" { "jpeg".into() } else { format.to_string_lossy() };
        asked.insert("type".to_owned(), format.into());
    }
    asked.extend(target.map(|target| ("target".to_owned(), target)));
    let timeout = options.get("timeout").and_then(Value::as_number);
    let image = page.step(world, title, "screenshot", asked, timeout).await?;
    let image = picture_in(image.as_ref());
    save(path.as_deref(), &image).map_err(|error| Stop::error(format!("page.screenshot(): {error}")))?;
    Ok(Bytes::value(image))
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
            let asked = own(world, INSERT_TAG, "argument", tag)?;
            page.step(world, title, "evaluate", within(asked), None).await?;
        }
        "setContent" => {
            let limit = second.field("timeout").as_number().or(page.navigation_timeout.get());
            let until = second.field("waitUntil").to_json().unwrap_or_else(|| "load".into());
            let work = async {
                let asked = own(world, REPLACE_CONTENT, "argument", first)?;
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
            let keep = world.is_answer_used();
            let polling = Some(options.field("polling").as_number());
            let call = PageCall { keep, polling, ..PageCall::new(&first, "argument", second) };
            let kept = page.step(world, title, "wait_for_function", within(call.params(world)?), limit).await?;
            if keep {
                return Ok(Value::Host(JsHandle::read(world, page, kept.as_ref())?));
            }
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
                ask("evaluate", own(world, EXPECT_MULTIPLE, "elements[0]", Value::Undefined)?).await?;
            }
            if !paths.is_empty() {
                let paths: Vec<_> = paths.iter().map(|path| snapshots::normal(&world.directory.join(&***path))).collect();
                if let Some(missing) = paths.iter().find(|path| !path.exists()) {
                    return Err(Stop::error(format!("{title}: there is no file {}", missing.display())));
                }
                return ask("set_files", params([("paths", json!(paths))])).await;
            }
            let content = |file: &Value| match file.field("buffer").as_host::<Bytes>() {
                Some(content) => Ok(json!({
                    "name": file.field("name").to_text(), "type": file.field("mimeType").to_text(),
                    "content": web::to_base64(&content.content()),
                })),
                None => Err(Stop::error(format!("{title}: a file needs a path, or a name, a mimeType and a buffer"))),
            };
            let content = files.iter().map(content).collect::<Flow<Vec<_>>>()?;
            let given = Value::from_json(&content.into());
            ask("evaluate", own(world, CHOOSE_FILES, "elements[0], argument", given)?).await
        };
        record(world, || title.to_owned(), "call", work).await
    }
}
