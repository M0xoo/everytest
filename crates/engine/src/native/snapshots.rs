//! What tests compare with files that an earlier run stored: pictures, texts and other data.

use std::{
    cell::Cell,
    fs, io,
    path::{Component, Path, PathBuf},
    rc::Rc,
    time::Duration,
};

use serde_json::json;
use sha1::{Digest, Sha1};
use tokio::time::Instant;

use super::{
    World,
    bridge::only_local,
    browser::{Locator, Page, Params, argument, failed},
    config::Project,
    images::{self, Difference, Tolerance},
    process::platform,
    request::read_file,
    scripts::picture_in,
    steps::RunningTest,
    value::{Fields, Flow, Stop, Value},
    web::Bytes,
};
use crate::worker::Snapshots;

const DEFAULT_TEMPLATE: &str = "{snapshotDir}/{testFileDir}/{testFileName}-snapshots/{arg}{-projectName}{-snapshotSuffix}{ext}";
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";

/// Where a snapshot is, and where to put what explains a difference.
struct Files {
    stored: PathBuf,
    /// In the output folder of the test, without its ending.
    output: PathBuf,
    extension: String,
}

/// Replaces what may not be in the name of a file.
fn safe(text: &str) -> String {
    let mut name = String::new();
    let mut is_replaced = false;
    for character in text.chars() {
        let is_fine = !character.is_ascii() || character.is_ascii_alphanumeric() || character == '-';
        if is_fine {
            name.push(character);
        } else if !is_replaced {
            name.push('-');
        }
        is_replaced = !is_fine;
    }
    name
}

/// Cuts the middle out of a long name, and puts a mark of the whole there.
fn shortened(text: &str, length: usize) -> String {
    let characters: Vec<char> = text.chars().collect();
    if characters.len() <= length {
        return text.to_owned();
    }
    let mark: String = Sha1::digest(text).iter().map(|byte| format!("{byte:02x}")).collect::<String>()[..5].to_owned();
    let kept = length - mark.len() - 2;
    let start: String = characters[..kept / 2].iter().collect();
    let end: String = characters[characters.len() - (kept - kept / 2)..].iter().collect();
    format!("{start}-{mark}-{end}")
}

fn extension_of(path: &Path) -> String {
    path.extension().map(|extension| format!(".{}", extension.to_string_lossy())).unwrap_or_default()
}

/// Fills in `{name}`, and `{/name}` with what comes before the name if there is a value.
fn fill(template: &str, values: &[(&str, &str)]) -> String {
    let mut filled = String::new();
    let mut rest = template;
    while let Some((before, after)) = rest.split_once('{') {
        filled += before;
        let known = after.split_once('}').and_then(|(name, after)| {
            let (lead, name) = name.char_indices().nth(1).map_or(("", name), |(at, _)| {
                if values.iter().any(|(known, _)| *known == name) { ("", name) } else { name.split_at(at) }
            });
            let (_, value) = values.iter().find(|(known, _)| *known == name)?;
            Some((lead, value, after))
        });
        match known {
            Some((lead, value, after)) => {
                filled += if value.is_empty() { "" } else { lead };
                filled += value;
                rest = after;
            }
            None => {
                filled.push('{');
                rest = after;
            }
        }
    }
    filled + rest
}

/// Without `.` and `..`.
pub fn normal(path: &Path) -> PathBuf {
    let mut normal = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => drop(normal.pop()),
            part => normal.push(part),
        }
    }
    normal
}

impl Files {
    fn find(
        world: &World,
        test: &RunningTest,
        project: &Project,
        name: &Value,
        usual_extension: &str,
        template: Option<String>,
    ) -> Self {
        let text = |field: &str| test.info.field(field).to_text();
        let titles: Vec<String> = match test.info.field("titlePath") {
            Value::List(titles) => titles.borrow().iter().skip(1).map(Value::to_text).collect(),
            _ => Vec::new(),
        };
        let title = world.for_a_name(&titles.join(" "));
        let (path, output, extension) = match name {
            Value::List(parts) => {
                let path: PathBuf = parts.borrow().iter().map(Value::to_text).collect();
                let extension = extension_of(&path);
                (path.with_extension(""), path.with_extension(""), extension)
            }
            Value::Undefined | Value::Null => {
                test.snapshots.set(test.snapshots.get() + 1);
                let name = format!("{title} {}", test.snapshots.get());
                (safe(&shortened(&name, 100)).into(), safe(&shortened(&name, 60)).into(), usual_extension.to_owned())
            }
            name => {
                let name = name.to_text();
                let extension = extension_of(Path::new(&name));
                let stem = &name[..name.len() - extension.len()];
                (safe(stem).into(), safe(&shortened(stem, 60)).into(), extension)
            }
        };
        let file = PathBuf::from(text("file"));
        let file = file.strip_prefix(&project.test_dir).unwrap_or(&file);
        let shown = |path: Option<&Path>| path.map(|path| path.display().to_string()).unwrap_or_default();
        let test_dir = project.test_dir.display().to_string();
        let template = template.or_else(|| project.snapshot_template.clone()).unwrap_or_else(|| DEFAULT_TEMPLATE.to_owned());
        let suffix = test.info.field("snapshotSuffix");
        let filled = fill(
            &template,
            &[
                ("testDir", &test_dir),
                ("snapshotDir", &project.snapshot_dir.display().to_string()),
                ("snapshotSuffix", &if suffix.is_nothing() { platform().to_owned() } else { suffix.to_text() }),
                ("testFileDir", &shown(file.parent())),
                ("platform", platform()),
                ("projectName", &safe(&project.name)),
                ("testName", &safe(&shortened(&title, 100))),
                ("testFileBaseName", &shown(file.file_stem().map(Path::new))),
                ("testFileName", &shown(file.file_name().map(Path::new))),
                ("testFilePath", &shown(Some(file))),
                ("arg", &shown(Some(&path))),
                ("ext", &extension),
            ],
        );
        Self { stored: normal(&project.root.join(filled)), output: Path::new(&text("outputDir")).join(output), extension }
    }

    /// Puts something next to what else the test left, and answers a line that names it.
    fn leave(&self, kind: &str, data: &[u8]) -> Flow<String> {
        let mut name = self.output.clone().into_os_string();
        name.push(format!("-{kind}{}", self.extension));
        store(Path::new(&name), data)?;
        Ok(Path::new(&name).display().to_string())
    }
}

fn store(path: &Path, data: &[u8]) -> Flow<()> {
    let stored = path.parent().map_or(Ok(()), fs::create_dir_all).and_then(|()| fs::write(path, data));
    stored.map_err(|error| Stop::error(format!("cannot write {}: {error}", path.display())))
}

fn load(path: &Path) -> Flow<Option<Vec<u8>>> {
    match fs::read(path) {
        Ok(data) => Ok(Some(data)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(Stop::error(format!("cannot read {}: {error}", path.display()))),
    }
}

/// `testInfo.snapshotPath()`
pub fn path(world: &World, arguments: &[Value]) -> Flow<Value> {
    let (test, project) = running(world, "testInfo.snapshotPath")?;
    let mut names: Vec<Value> = arguments.to_vec();
    let kind = names.pop_if(|last| matches!(last, Value::Object(_))).map_or(Value::Undefined, |options| options.field("kind"));
    let template = (kind.to_text() == "screenshot").then(|| template_of(&project)).flatten();
    let before = test.snapshots.get();
    let name = if names.len() > 1 { Value::list(names) } else { names.pop().unwrap_or_default() };
    let files = Files::find(world, &test, &project, &name, if template.is_some() { ".png" } else { ".txt" }, template);
    test.snapshots.set(before);
    Ok(files.stored.display().to_string().into())
}

/// Where the config wants screenshots, if it says so.
fn template_of(project: &Project) -> Option<String> {
    project.expect.get("toHaveScreenshot")?.field("pathTemplate").as_text().map(ToString::to_string)
}

/// How a matcher was called: the name of the snapshot and its options, on top of those of the config.
struct Asked {
    name: Value,
    options: Fields,
}

impl Asked {
    const KNOWN: [&str; 18] = [
        "animations",
        "caret",
        "clip",
        "fullPage",
        "mask",
        "maskColor",
        "maxDiffPixelRatio",
        "maxDiffPixels",
        "name",
        "omitBackground",
        "pathTemplate",
        "scale",
        "style",
        "stylePath",
        "threshold",
        "timeout",
        "comparator",
        "_comparator",
    ];

    fn read(project: &Project, matcher: &str, arguments: &[Value]) -> Flow<Self> {
        let first = argument(arguments, 0);
        let (name, own) =
            if let Value::Object(_) = first { (first.field("name"), first) } else { (first, argument(arguments, 1)) };
        let mut options = match project.expect.get(matcher) {
            Some(Value::Object(usual)) => usual.fields.borrow().clone(),
            _ => Fields::default(),
        };
        // These are not for a config to say.
        for field in ["clip", "fullPage", "mask", "name", "omitBackground", "timeout"] {
            options.shift_remove(field);
        }
        if let Value::Object(own) = own {
            options.extend(own.fields.borrow().iter().map(|(name, value)| (name.clone(), value.clone())));
        }
        if let Some(name) = options.keys().find(|name| !Self::KNOWN.contains(&&***name)) {
            return Err(Stop::gap(format_args!("the option \"{name}\" of {matcher}()")));
        }
        let comparator = ["comparator", "_comparator"].iter().find_map(|name| options.get(*name));
        if comparator.is_some_and(|comparator| comparator.as_text().is_some_and(|name| **name != *"pixelmatch")) {
            return Err(Stop::gap("another comparator of pictures"));
        }
        Ok(Self { name, options })
    }

    fn number(&self, name: &str) -> Option<f64> {
        self.options.get(name).and_then(Value::as_number)
    }

    fn tolerance(&self) -> Flow<Tolerance> {
        let (pixels, ratio) = (self.number("maxDiffPixels"), self.number("maxDiffPixelRatio"));
        if pixels.is_some_and(|pixels| pixels < 0.0) {
            return Err(Stop::error("`maxDiffPixels` option value must be non-negative integer"));
        }
        if ratio.is_some_and(|ratio| !(0.0..=1.0).contains(&ratio)) {
            return Err(Stop::error("`maxDiffPixelRatio` option value must be between 0 and 1"));
        }
        Ok(Tolerance { threshold: self.number("threshold").unwrap_or(0.2), pixels, ratio })
    }
}

/// A snapshot that a test asks for, and the test.
struct Snapshot<'a> {
    title: &'a str,
    test: Rc<RunningTest>,
    update: Option<Snapshots>,
    files: Files,
}

impl Snapshot<'_> {
    fn failure(&self, what: &str, left: Vec<(&str, String)>) -> Stop {
        let mut lines = vec![format!("{} failed", self.title), String::new(), what.to_owned(), String::new()];
        lines.extend(left.into_iter().map(|(name, path)| format!("{name:<9} {path}")));
        Stop::error(lines.join("\n").trim_end())
    }

    /// There is nothing to compare with yet.
    fn missing(&self, received: &[u8]) -> Flow<()> {
        let stored = self.files.stored.display();
        if self.update == Some(Snapshots::None) {
            let left = vec![("Received:", self.files.leave("actual", received)?)];
            return Err(self.failure(&format!("A snapshot doesn't exist at {stored}."), left));
        }
        store(&self.files.stored, received)?;
        if self.update.is_none() {
            self.files.leave("actual", received)?;
            // The next attempt would find what this one wrote.
            self.test.is_final.set(true);
            let error = Stop::error(format!("A snapshot doesn't exist at {stored}, writing actual."));
            self.test.soft_errors.borrow_mut().push(error);
        }
        Ok(())
    }

    fn missing_for_not(&self) -> Stop {
        let hint =
            if self.update == Some(Snapshots::None) { "." } else { ", matchers using \".not\" won't write them automatically." };
        self.failure(&format!("A snapshot doesn't exist at {}{hint}", self.files.stored.display()), Vec::new())
    }

    fn different(&self, received: &[u8], what: &str, picture: Option<&[u8]>) -> Stop {
        let left = || {
            let mut left = vec![
                ("Expected:", self.files.stored.display().to_string()),
                ("Received:", self.files.leave("actual", received)?),
            ];
            if let Some(picture) = picture {
                left.push(("Diff:", self.files.leave("diff", picture)?));
            }
            Ok(left)
        };
        match left() {
            Ok(left) => self.failure(what, left),
            Err(stop) => stop,
        }
    }

    fn same_for_not(&self) -> Stop {
        self.failure("Expected result should be different from the actual one.", Vec::new())
    }

    fn renews(&self) -> bool {
        matches!(self.update, Some(Snapshots::All | Snapshots::Changed))
    }
}

/// The lines around the first difference of two texts.
pub fn first_difference(received: &str, expected: &str) -> Option<String> {
    const AROUND: usize = 3;
    const SHOWN: usize = 12;
    let (received, expected) = (received.strip_suffix('\n').unwrap_or(received), expected.strip_suffix('\n').unwrap_or(expected));
    if received == expected {
        return None;
    }
    let (new, old): (Vec<_>, Vec<_>) = (received.split('\n').collect(), expected.split('\n').collect());
    let start = new.iter().zip(&old).take_while(|(new, old)| new == old).count();
    let rest = new.len().min(old.len()) - start;
    let end = new.iter().rev().zip(old.iter().rev()).take(rest).take_while(|(new, old)| new == old).count();
    let mut lines = vec![format!("They differ from line {} on:", start + 1)];
    lines.extend(old[start.saturating_sub(AROUND)..start].iter().map(|line| format!("  {line}")));
    for (sign, all) in [('-', &old), ('+', &new)] {
        let changed = &all[start..all.len() - end];
        lines.extend(changed.iter().take(SHOWN).map(|line| format!("{sign} {line}")));
        if changed.len() > SHOWN {
            lines.push(format!("{sign} … {} more lines", changed.len() - SHOWN));
        }
    }
    lines.extend(old[old.len() - end..].iter().take(AROUND).map(|line| format!("  {line}")));
    Some(lines.join("\n"))
}

fn running(world: &World, matcher: &str) -> Flow<(Rc<RunningTest>, Rc<Project>)> {
    let test = world.test().ok_or_else(|| Stop::error(format!("{matcher}() must be called during the test")))?;
    let project = world.project.borrow().clone().ok_or_else(|| Stop::error("there is no project"))?;
    Ok((test, project))
}

/// `expect(value).toMatchSnapshot()`
pub fn check_value(world: &World, received: &Value, not: bool, arguments: &[Value]) -> Flow<()> {
    let (test, project) = running(world, "toMatchSnapshot")?;
    if project.ignores_snapshots {
        return Ok(());
    }
    only_local(received, "comparing it with a snapshot")?;
    let (data, usual) = match (received, received.as_host::<Bytes>()) {
        (_, Some(bytes)) => {
            let kind = match &bytes.content()[..] {
                data if data.starts_with(PNG) => ".png",
                [0xff, 0xd8, 0xff, ..] => ".jpg",
                [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => ".webp",
                _ => ".dat",
            };
            (bytes.content().clone(), kind)
        }
        (Value::Text(text), _) => (text.as_bytes().to_vec(), ".txt"),
        (other, _) => return Err(Stop::gap(format_args!("toMatchSnapshot() of {}", other.show()))),
    };
    let asked = Asked::read(&project, "toMatchSnapshot", arguments)?;
    let files = Files::find(world, &test, &project, &asked.name, usual, None);
    let title = format!("expect(received){}.toMatchSnapshot(expected)", if not { ".not" } else { "" });
    let snapshot = Snapshot { title: &title, test, update: project.update_snapshots, files };
    let Some(expected) = load(&snapshot.files.stored)? else {
        return if not { Err(snapshot.missing_for_not()) } else { snapshot.missing(&data) };
    };
    let found = match &*snapshot.files.extension {
        ".png" => images::compare(&data, &expected, &asked.tolerance()?).map_err(Stop::error)?,
        ".jpg" | ".jpeg" | ".webp" if data != expected => return Err(Stop::gap("comparing pictures that are no PNG")),
        _ if data == expected => None,
        _ => {
            let message = match (received, String::from_utf8(expected)) {
                (Value::Text(received), Ok(expected)) => first_difference(received, &expected),
                _ => Some("Buffers differ".to_owned()),
            };
            message.map(|message| Difference { message, picture: Vec::new() })
        }
    };
    match found {
        None if not => Err(snapshot.same_for_not()),
        None => Ok(()),
        Some(_) if not => Ok(()),
        Some(_) if snapshot.renews() => store(&snapshot.files.stored, &data),
        Some(Difference { message, picture }) => {
            Err(snapshot.different(&data, &message, Some(&*picture).filter(|picture| !picture.is_empty())))
        }
    }
}

/// What of `options` the plugin has to know to take a picture. `usual` says what holds without them.
pub fn picture(world: &World, options: &Fields, usual: &[(&str, &str)]) -> Flow<Params> {
    let said = |name: &str| {
        let own = options.get(name).and_then(Value::as_text).map(|text| text.to_string());
        own.or_else(|| usual.iter().find(|(known, _)| *known == name).map(|(_, value)| (*value).to_owned()))
    };
    let mut style = options.get("style").and_then(Value::as_text).map(ToString::to_string).unwrap_or_default();
    let files = match options.get("stylePath") {
        Some(Value::List(files)) => files.borrow().clone(),
        Some(Value::Undefined) | None => Vec::new(),
        Some(file) => vec![file.clone()],
    };
    for file in files {
        style += &String::from_utf8_lossy(&read_file(world, &file.to_text())?);
    }
    let mut masks = Vec::new();
    if let Some(Value::List(mask)) = options.get("mask") {
        for locator in &*mask.borrow() {
            let locator = locator.as_host::<Locator>().ok_or_else(|| Stop::type_error("mask: expected locators"))?;
            masks.push(locator.parts.clone().into());
        }
    }
    let plain = |name: &str| options.get(name).and_then(Value::to_json).unwrap_or_default();
    Ok(super::browser::params([
        ("type", plain("type")),
        ("quality", plain("quality")),
        ("fullPage", plain("fullPage")),
        ("clip", plain("clip")),
        ("omitBackground", plain("omitBackground")),
        ("cssScale", said("scale").is_some_and(|scale| scale == "css").into()),
        ("hidesCaret", said("caret").is_none_or(|caret| caret != "initial").into()),
        ("stopsAnimations", said("animations").is_some_and(|animations| animations == "disabled").into()),
        ("style", if style.is_empty() { json!(null) } else { style.into() }),
        ("mask", serde_json::Value::Array(masks)),
        ("maskColor", plain("maskColor")),
    ]))
}

/// `expect(page).toHaveScreenshot()`
pub async fn check_screen(
    world: &World,
    title: &str,
    page: &Rc<Page>,
    locator: Option<&Locator>,
    not: bool,
    timeout: Option<f64>,
    arguments: &[Value],
) -> Flow<()> {
    let (test, project) = running(world, "toHaveScreenshot")?;
    if project.ignores_snapshots {
        return Ok(());
    }
    let asked = Asked::read(&project, "toHaveScreenshot", arguments)?;
    let tolerance = asked.tolerance()?;
    let template = asked.options.get("pathTemplate").and_then(Value::as_text).map(ToString::to_string);
    let files = Files::find(world, &test, &project, &asked.name, ".png", template);
    if files.extension != ".png" {
        return Err(if files.extension == ".webp" {
            Stop::gap("comparing pictures that are no PNG")
        } else {
            Stop::error(format!("Screenshot name \"{}\" must have a '.png' extension", files.stored.display()))
        });
    }
    let snapshot = Snapshot { title, test, update: project.update_snapshots, files };
    let stored = load(&snapshot.files.stored)?;
    if stored.is_none() && not {
        return Err(snapshot.missing_for_not());
    }
    let mut wanted = picture(world, &asked.options, &[("animations", "disabled"), ("scale", "css")])?;
    if let Some(locator) = locator {
        wanted.insert("target".to_owned(), locator.parts.clone().into());
    }

    let limit = world.time_left(asked.number("timeout").or(timeout));
    let deadline = Instant::now() + Duration::from_millis(limit);
    let turn = Cell::new(0);
    // Every picture is given more time than the one before to become the right one.
    let take = async || {
        let pause = [0, 100, 250, 500].get(turn.replace(turn.get() + 1)).copied().unwrap_or(1000);
        let mut wanted = wanted.clone();
        wanted.insert("settle".to_owned(), pause.into());
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Ok(None);
        }
        #[expect(clippy::cast_precision_loss, reason = "milliseconds of a test")]
        let left = left.as_millis().max(1) as f64;
        let reply = page.ask(world, "screenshot", wanted, Some(left)).await.map_err(|error| failed(title, &error))?;
        Ok(Some(picture_in(reply.as_ref())))
    };
    let compare = |received: &[u8], expected: &[u8]| images::compare(received, expected, &tolerance).map_err(Stop::error);

    if let Some(expected) = stored.as_ref().filter(|_| not) {
        while let Some(received) = take().await? {
            if compare(&received, expected)?.is_some() {
                return Ok(());
            }
        }
        return Err(snapshot.same_for_not());
    }
    let expected = stored.filter(|_| snapshot.update != Some(Snapshots::All));
    let Some(first) = take().await? else { return Err(Stop::error(format!("{title}: there was no time left"))) };
    if let Some(expected) = &expected
        && compare(&first, expected)?.is_none()
    {
        return Ok(());
    }
    // It may still be changing. What counts is a picture that is the same twice.
    let mut last = first;
    loop {
        let Some(next) = take().await? else {
            let what = "Failed to take two consecutive stable screenshots.";
            return Err(snapshot.different(&last, what, None));
        };
        let has_settled = compare(&next, &last)?.is_none();
        last = next;
        if has_settled {
            break;
        }
    }
    let Some(expected) = expected else {
        return if snapshot.update == Some(Snapshots::All) {
            store(&snapshot.files.stored, &last)
        } else {
            snapshot.missing(&last)
        };
    };
    match compare(&last, &expected)? {
        None => Ok(()),
        Some(_) if snapshot.renews() => store(&snapshot.files.stored, &last),
        Some(Difference { message, picture }) => Err(snapshot.different(&last, &message, Some(&picture))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_files_as_playwright_does() {
        assert_eq!(safe("Export snapshots › Arrows (dark) 1"), "Export-snapshots-›-Arrows-dark-1");
        assert_eq!(shortened("short", 100), "short");
        let long = shortened(&"x".repeat(150), 100);
        assert_eq!(long.len(), 100);
        assert!(long.starts_with(&"x".repeat(46)) && long.ends_with(&"x".repeat(47)));
    }

    #[test]
    fn fills_templates() {
        let values = [("arg", "a"), ("projectName", ""), ("platform", "linux"), ("ext", ".png")];
        assert_eq!(fill("{arg}{-projectName}{-platform}{ext}", &values), "a-linux.png");
        assert_eq!(fill("{other}/{arg}", &values), "{other}/a");
    }

    #[test]
    fn shows_where_texts_differ() {
        assert_eq!(first_difference("a\n", "a"), None);
        assert_eq!(first_difference("a\nx\nc", "a\nb\nc").unwrap(), "They differ from line 2 on:\n  a\n- b\n+ x\n  c");
    }
}
