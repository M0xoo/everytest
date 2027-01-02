//! Writes a flow down as TypeScript, and remembers which line of it every line came from.

use std::path::Path;

use everytest_language::Position;
use everytest_playwright::SyntaxError;

use crate::{
    COMMANDS, SCRIPT, fields, script,
    text::{self, expression, is_identifier, quoted},
    yaml::{Kind, Node},
};

/// All commands besides those that hold others, or run a file.
const KNOWN: &[&str] = &[
    "addMedia",
    "assertDarkMode",
    "assertLightMode",
    "assertNoDefectsWithAI",
    "assertNotVisible",
    "assertScreenshot",
    "assertTrue",
    "assertVisible",
    "assertWithAI",
    "back",
    "clearKeychain",
    "clearState",
    "copyTextFrom",
    "doubleTapOn",
    "eraseText",
    "extendedWaitUntil",
    "extractTextWithAI",
    "hideKeyboard",
    "inputRandomCityName",
    "inputRandomColorName",
    "inputRandomCountryName",
    "inputRandomEmail",
    "inputRandomNumber",
    "inputRandomPersonName",
    "inputRandomText",
    "inputText",
    "killApp",
    "launchApp",
    "longPressOn",
    "openLink",
    "pasteText",
    "pressKey",
    "scroll",
    "scrollUntilVisible",
    "setAirplaneMode",
    "setClipboard",
    "setDarkMode",
    "setLocation",
    "setOrientation",
    "setPermissions",
    "startRecording",
    "stopApp",
    "stopRecording",
    "swipe",
    "takeScreenshot",
    "tapOn",
    "toggleAirplaneMode",
    "toggleDarkMode",
    "travel",
    "waitForAnimationToEnd",
];

type Outcome<T = ()> = Result<T, SyntaxError>;

/// TypeScript, and the place in the flow that each of its lines stands for.
#[derive(Default)]
pub struct Written {
    pub text: String,
    pub origins: Vec<Position>,
}

impl Written {
    fn line(&mut self, at: Position, text: &str) {
        for line in text.split('\n') {
            self.text += line;
            self.text.push('\n');
            self.origins.push(at);
        }
    }
}

struct Writer<'f> {
    out: Written,
    folder: &'f Path,
    /// The files it runs, in the order in which they are imported.
    files: Vec<(Position, String)>,
    /// How many scopes of variables there are around what is being written.
    depth: usize,
}

/// Writes a flow. `free` are the names in it that nobody declares.
pub fn flow(documents: &[Node], name: &str, folder: &Path, free: &[String]) -> Outcome<Written> {
    let top = Position { line: 1, column: 1 };
    let missing = |message: &str| SyntaxError { at: top, message: message.to_owned() };
    let (config, commands) = match documents {
        [config, commands] => (config, commands),
        [_] => return Err(missing("a flow has two parts with `---` between them: its config, and its commands")),
        [] => return Err(missing("this flow is empty")),
        [_, _, more, ..] => return Err(more.error("a flow has no more than two parts")),
    };
    let app = config.get("url").or_else(|| config.get("appId"));
    let app = app.ok_or_else(|| config.error("the config needs an `appId` or a `url`"))?;

    let mut writer = Writer { out: Written::default(), folder, files: Vec::new(), depth: 0 };
    writer.out.line(top, "export const run = async ($maestro, $outer) => {");
    writer.out.line(top, &format!("const {{ {} }} = $maestro.shared;", script::SHARED));
    let env = config.get("env").map(Node::entries).unwrap_or_default();
    let mut names: Vec<&str> = env.iter().filter_map(|(name, _)| name.text()).filter(|name| is_identifier(name)).collect();
    names.extend(free.iter().map(String::as_str));
    names.sort_unstable();
    names.dedup();
    if !names.is_empty() {
        writer.out.line(top, &format!("let {{ {} }} = $outer;", names.join(", ")));
    }
    writer.out.line(top, "const $env0 = { ...$outer };");
    writer.define(env);
    writer.out.line(app.at, &format!("const $flow = $maestro.flow({}, {});", value(app), quoted(&folder.to_string_lossy())));
    writer.out.line(top, "await $flow.run(async () => {");
    writer.commands(config.get("onFlowStart"))?;
    writer.out.line(top, "}, async () => {");
    writer.commands(Some(commands))?;
    writer.out.line(top, "}, async () => {");
    writer.commands(config.get("onFlowComplete"))?;
    writer.out.line(top, "});\n};");

    let title = config.get("name").and_then(Node::text).unwrap_or(name);
    let tags = config.get("tags").map(Node::items).unwrap_or_default().iter().filter_map(Node::text);
    let tags: Vec<_> = tags.map(|tag| quoted(&format!("@{}", tag.trim_start_matches('@')))).collect();
    let properties = config.get("properties").map(Node::entries).unwrap_or_default().iter();
    let properties: Vec<_> = properties
        .filter_map(|(name, value)| Some(format!("{{ type: {}, description: {} }}", quoted(name.text()?), quoted(value.text()?))))
        .collect();
    let (title, file) = (quoted(title), quoted(name));
    let on = |app: &str| {
        let run = |more: &str| {
            format!(
                "$test({title}, $about, async ({{ {app}{more} }}) => run($begin({app}, $platform{more}), $variables({file})))"
            )
        };
        format!("{{ if ($hasAgent) {}; else {}; }}", run(", agent"), run(""))
    };
    writer.out.line(
        top,
        &format!(
            "export const declare = () => {{ const $platform = $platformFor({is_web}); $test.use($options($platform)); \
             const $about = {{ tag: [{}], annotation: [{}] }}; \
             if ($platform === \"ios\") {ios} else if ($platform === \"web\") {web} else {android} }};",
            tags.join(", "),
            properties.join(", "),
            is_web = config.get("url").is_some() || app.text().is_some_and(|app| app.starts_with("http")),
            ios = on("ios"),
            web = on("web"),
            android = on("android"),
        ),
    );
    writer.out.line(
        top,
        &format!(
            "import {{ begin as $begin, hasAgent as $hasAgent, options as $options, platformFor as $platformFor, test as $test, variables as $variables }} from {};",
            quoted(COMMANDS)
        ),
    );
    for (index, (at, file)) in std::mem::take(&mut writer.files).into_iter().enumerate() {
        let import = match file.strip_prefix(SCRIPT) {
            Some(_) => format!("import $file{index} from {};", quoted(&file)),
            None => format!("import {{ run as $file{index} }} from {};", quoted(&file)),
        };
        writer.out.line(at, &import);
    }
    Ok(writer.out)
}

impl Writer<'_> {
    /// Gives variables their values, which can refer to those of before.
    fn define(&mut self, env: &[(Node, Node)]) {
        for (name, content) in env {
            let Some(name) = name.text() else { continue };
            self.out.line(content.at, &format!("$env{}[{}] = {};", self.depth, quoted(name), value(content)));
        }
        for name in env.iter().filter_map(|(name, _)| name.text()).filter(|name| is_identifier(name)) {
            self.out.line(Position { line: 1, column: 1 }, &format!("{name} = $env{}.{name};", self.depth));
        }
    }

    fn commands(&mut self, commands: Option<&Node>) -> Outcome {
        let Some(commands) = commands else { return Ok(()) };
        match &commands.kind {
            Kind::List(items) => items.iter().try_for_each(|item| self.command(item)),
            _ if commands.is_nothing() => Ok(()),
            _ => Err(commands.error("expected a list of commands, each beginning with `-`")),
        }
    }

    fn command(&mut self, item: &Node) -> Outcome {
        let nothing = Node { at: item.at, kind: Kind::Scalar(String::new(), true) };
        let (name, given) = match &item.kind {
            Kind::Scalar(name, _) => (name.as_str(), &nothing),
            Kind::Map(entries) => match entries.as_slice() {
                [(name, given)] => (name.text().unwrap_or_default(), given),
                _ => return Err(item.error("one command has one name; is the indentation right?")),
            },
            Kind::List(_) => return Err(item.error("expected a command")),
        };
        checked(item, name, given)?;
        match name {
            "runFlow" => {
                self.begin(item, name, given);
                self.nested(item, given)?;
            }
            "retry" => {
                self.begin(item, name, given);
                self.nested(item, given)?;
            }
            "repeat" => {
                self.begin(item, name, given);
                let commands = given.get("commands").ok_or_else(|| item.error("repeat needs `commands`"))?;
                self.commands(Some(commands))?;
            }
            "runScript" => {
                self.begin(item, name, given);
                let file = given.text().or_else(|| given.get("file")?.text());
                let file = file.ok_or_else(|| item.error("runScript needs a `file`"))?;
                let called = self.file(item, SCRIPT, file)?;
                let env = self.env(given);
                self.out.line(item.at, &format!("await {called}($maestro.shared, {env});"));
            }
            "evalScript" => {
                self.begin(item, name, given);
                let script = given.text().or_else(|| given.get("script")?.text()).unwrap_or_default();
                for script in text::scripts(script) {
                    self.out.line(item.at, &format!("{{ {script}\n}}"));
                }
            }
            known if KNOWN.contains(&known) => {
                if known == "addMedia" {
                    self.media(item, given)?;
                }
                let keep = if known == "extractTextWithAI" { self.keep(given) } else { String::new() };
                self.out.line(item.at, &format!("await $flow.do({}, () => ({}){keep});", quoted(name), value(given)));
                return Ok(());
            }
            unknown => return Err(item.error(format!("Maestro has no command `{unknown}`"))),
        }
        self.out.line(item.at, "});");
        Ok(())
    }

    /// Opens a command that others are in. Its conditions can be asked again.
    fn begin(&mut self, item: &Node, name: &str, given: &Node) {
        let inner = ["commands", "env", "script"];
        let about = match &given.kind {
            Kind::Map(entries) => {
                let told = entries.iter().filter(|(key, _)| !key.text().is_some_and(|key| inner.contains(&key)));
                object(told)
            }
            _ if name == "evalScript" || given.is_nothing() => "{}".to_owned(),
            _ => format!("{{ file: {} }}", value(given)),
        };
        self.out.line(item.at, &format!("await $flow.do({}, () => ({about}), async () => {{", quoted(name)));
    }

    /// What `runFlow` and `retry` run: commands, or another flow.
    fn nested(&mut self, item: &Node, given: &Node) -> Outcome {
        let file = given.text().or_else(|| given.get("file")?.text());
        match (file, given.get("commands")) {
            (Some(file), None) => {
                let called = self.file(item, "", file)?;
                let env = self.env(given);
                self.out.line(item.at, &format!("await {called}($maestro, {env});"));
                Ok(())
            }
            (None, Some(commands)) => {
                let env = given.get("env").map(Node::entries).unwrap_or_default();
                let named = env.iter().filter_map(|(name, content)| Some((name.text()?, content)));
                let named: Vec<_> = named.filter(|(name, _)| is_identifier(name)).collect();
                let names: Vec<_> = named.iter().map(|(name, _)| *name).collect();
                let whole = self.env(given);
                self.depth += 1;
                let parameters = [vec![format!("$env{}", self.depth)], names.iter().map(ToString::to_string).collect()].concat();
                self.out.line(item.at, &format!("await (async ({}) => {{", parameters.join(", ")));
                // Maestro defines them once for every command, and all of that before the first one.
                let is_plain =
                    env.iter().all(|(_, content)| content.text().is_none_or(|text| text::scripts(text).next().is_none()));
                for _ in commands.items().iter().skip(1).filter(|_| !is_plain) {
                    self.define(env);
                }
                self.commands(Some(commands))?;
                self.depth -= 1;
                let values = [vec![whole], named.iter().map(|(_, content)| value(content)).collect()].concat();
                self.out.line(item.at, &format!("}})({});", values.join(", ")));
                Ok(())
            }
            (None, None) => Err(item.error("expected a `file` or `commands`")),
            (Some(_), Some(_)) => Err(item.error("expected either a `file` or `commands`, not both")),
        }
    }

    /// Puts what was read into the variable that is meant.
    fn keep(&self, given: &Node) -> String {
        let name = given.get("outputVariable").and_then(Node::text).unwrap_or("aiOutput");
        let own = if is_identifier(name) { format!(" {name} = $text;") } else { String::new() };
        format!(", ($text) => {{ $env{}[{}] = $text;{own} }}", self.depth, quoted(name))
    }

    /// The variables for what is inside.
    fn env(&self, given: &Node) -> String {
        let own = given.get("env").map(|env| object(env.entries().iter())).unwrap_or_else(|| "{}".to_owned());
        format!("{{ ...$env{}, ...{own} }}", self.depth)
    }

    /// Finds pictures and videos that are not there, or that no phone takes.
    fn media(&self, item: &Node, given: &Node) -> Outcome {
        const KINDS: &[&str] = &["gif", "jpeg", "jpg", "mp4", "png"];
        let files = given.get("files").unwrap_or(given);
        if files.items().is_empty() {
            return Err(item.error("addMedia needs a list of files"));
        }
        for (node, file) in files.items().iter().filter_map(|file| Some((file, file.text()?))) {
            if file.contains("${") {
                continue;
            }
            if !self.folder.join(file).is_file() {
                return Err(node.error(format!("there is no file {file}")));
            }
            if !file.rsplit_once('.').is_some_and(|(_, kind)| KINDS.contains(&kind)) {
                return Err(node.error(format!("{file} is none of {}", KINDS.join(", "))));
            }
        }
        Ok(())
    }

    fn file(&mut self, item: &Node, kind: &str, file: &str) -> Outcome<String> {
        if !self.folder.join(file).is_file() {
            return Err(item.error(format!("there is no file {file}")));
        }
        let file = format!("{kind}{}", relative(file));
        let known = self.files.iter().position(|(_, known)| *known == file);
        let index = known.unwrap_or_else(|| {
            self.files.push((item.at, file));
            self.files.len() - 1
        });
        Ok(format!("$file{index}"))
    }
}

/// Finds fields nobody knows, and values there cannot be.
fn checked(item: &Node, command: &str, given: &Node) -> Outcome {
    for (key, content) in given.entries() {
        let field = key.text().unwrap_or_default();
        if !fields::has(command, field) {
            return Err(key.error(format!("`{command}` has no `{field}`")));
        }
        if fields::is_selecting(field) {
            checked_selector(content)?;
        }
        if matches!(field, "when" | "while") {
            checked_condition(content)?;
        }
        if command == "extendedWaitUntil" && matches!(field, "visible" | "notVisible") {
            checked_selector(content)?;
        }
    }
    let (field, known, what) = match command {
        "pressKey" => ("key", fields::KEYS, "key"),
        "setOrientation" => ("orientation", fields::ORIENTATIONS, "orientation"),
        _ => return Ok(()),
    };
    let text = given.text().or_else(|| given.get(field)?.text());
    let text = text.ok_or_else(|| item.error(format!("`{command}` needs a `{field}`")))?;
    let plain = text.to_lowercase();
    let plain = if command == "pressKey" { plain } else { plain.replace('_', "") };
    if text.contains("${") || known.contains(&plain.as_str()) {
        Ok(())
    } else {
        Err(item.error(format!("unknown {what} `{text}`")))
    }
}

fn checked_selector(selector: &Node) -> Outcome {
    if !selector.items().is_empty() {
        return selector.items().iter().try_for_each(checked_selector);
    }
    for (key, content) in selector.entries() {
        let field = key.text().unwrap_or_default();
        if !fields::is_of_selector(field) {
            return Err(key.error(format!("a selector has no `{field}`")));
        }
        if fields::is_selecting(field) {
            checked_selector(content)?;
        }
    }
    Ok(())
}

fn checked_condition(condition: &Node) -> Outcome {
    for (key, content) in condition.entries() {
        match key.text().unwrap_or_default() {
            "visible" | "notVisible" => checked_selector(content)?,
            "platform" | "true" | "label" | "optional" => {}
            field => return Err(key.error(format!("a condition has no `{field}`"))),
        }
    }
    Ok(())
}

/// Imports of files next to this one begin with a dot.
fn relative(file: &str) -> String {
    if file.starts_with('.') { file.to_owned() } else { format!("./{file}") }
}

fn object<'n>(entries: impl Iterator<Item = &'n (Node, Node)>) -> String {
    let entries = entries.filter_map(|(key, content)| {
        let name = key.text()?;
        Some(format!("{}: {}", quoted(name), if name == "arguments" { typed(content) } else { value(content) }))
    });
    format!("{{ {} }}", entries.collect::<Vec<_>>().join(", "))
}

/// All values are texts, as only the commands know what they want.
fn value(node: &Node) -> String {
    match &node.kind {
        _ if node.is_nothing() => "undefined".to_owned(),
        Kind::Scalar(text, _) => expression(text),
        Kind::List(items) => format!("[{}]", items.iter().map(value).collect::<Vec<_>>().join(", ")),
        Kind::Map(entries) => object(entries.iter()),
    }
}

/// Values as YAML itself understands them.
fn typed(node: &Node) -> String {
    match &node.kind {
        Kind::Scalar(text, true) if matches!(text.as_str(), "true" | "false") || text.parse::<f64>().is_ok() => text.clone(),
        Kind::Map(entries) => {
            let entries =
                entries.iter().filter_map(|(key, content)| Some(format!("{}: {}", quoted(key.text()?), typed(content))));
            format!("{{ {} }}", entries.collect::<Vec<_>>().join(", "))
        }
        _ => value(node),
    }
}
