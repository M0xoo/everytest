//! Which reports a run gives, from the `reporter` option of the config or the command line.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

use serde_json::{Map, Value};

use super::told::Chosen;
use crate::plugin;

use super::html;
use crate::worker::Shard;

/// How tests are shown as they finish.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    List,
    Line,
    Dot,
    Nothing,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Json,
    Junit,
    Html,
    Blob,
}

impl Format {
    fn name(self) -> &'static str {
        match self {
            Self::Json => "JSON",
            Self::Junit => "JUNIT",
            Self::Html => "HTML",
            Self::Blob => "BLOB",
        }
    }
}

/// A report for another program.
#[derive(Debug, PartialEq)]
pub struct Document {
    pub format: Format,
    pub options: Value,
    /// Our own output, if there is no file.
    pub file: Option<PathBuf>,
}

impl Document {
    /// Whether it was told which file to write, and not only which folder.
    pub fn has_own_file(&self, env: &HashMap<String, String>) -> bool {
        let from_env = env.get(&format!("PLAYWRIGHT_{}_OUTPUT_FILE", self.format.name()));
        from_env.is_some_and(|file| !file.is_empty()) || self.options["outputFile"].is_string()
    }
}

#[derive(Debug, PartialEq)]
pub struct Reporters {
    pub screen: Screen,
    /// Whether failures are marked in the pull request.
    pub github: bool,
    pub documents: Vec<Document>,
    /// Those that Playwright has to do once the run is over, with their options.
    pub elsewhere: Vec<(String, Value)>,
    pub plugins: Vec<Chosen>,
}

impl Reporters {
    pub fn read(option: &Value, env: &HashMap<String, String>, root: &Path, directory: &Path, shard: Option<Shard>) -> Self {
        let mut plugins = Vec::new();
        let given = match option {
            Value::Object(one) => {
                plugins.extend(chosen(one));
                Vec::new()
            }
            Value::String(name) => vec![(name.clone(), Value::Null)],
            Value::Array(all) => all
                .iter()
                .filter_map(|one| match one {
                    Value::String(name) => Some((name.clone(), Value::Null)),
                    Value::Object(one) => {
                        plugins.extend(chosen(one));
                        None
                    }
                    one => Some((one[0].as_str()?.to_owned(), one[1].clone())),
                })
                .collect(),
            _ => Vec::new(),
        };
        let mut reporters =
            Self { screen: Screen::Nothing, github: false, documents: Vec::new(), elsewhere: Vec::new(), plugins };
        let mut is_silent = false;
        for (name, options) in given {
            let format = match name.as_str() {
                "list" => {
                    reporters.screen = Screen::List;
                    continue;
                }
                "line" => {
                    reporters.screen = Screen::Line;
                    continue;
                }
                "dot" => {
                    reporters.screen = Screen::Dot;
                    continue;
                }
                "null" => {
                    is_silent = true;
                    continue;
                }
                "github" => {
                    reporters.github = true;
                    continue;
                }
                "json" => Format::Json,
                "junit" => Format::Junit,
                "html" => Format::Html,
                "blob" => Format::Blob,
                // Playwright's own can be files too, which are no programs.
                _ if !name.contains(['/', '\\']) && plugin::locate(&name, root).is_some() => {
                    let options = options.as_object().cloned().unwrap_or_default();
                    reporters.plugins.push(Chosen { name, options });
                    continue;
                }
                _ => {
                    reporters.elsewhere.push((name, options));
                    continue;
                }
            };
            let file = output_file(format, &options, env, root, directory, shard);
            reporters.documents.push(Document { format, options, file });
        }
        if reporters.screen == Screen::Nothing && !is_silent && !reporters.is_for_a_program() {
            reporters.screen = Screen::List;
        }
        reporters
    }

    /// Whether our output is read by a program, so that nothing else may be in it.
    pub fn is_for_a_program(&self) -> bool {
        self.documents.iter().any(|document| document.file.is_none())
    }
}

/// A plugin as every file names it: `{ plugin: './tools/slack.mjs', channel: '#tests' }`.
fn chosen(given: &Map<String, Value>) -> Option<Chosen> {
    let name = given.get("plugin")?.as_str()?.to_owned();
    let options = given.iter().filter(|(name, _)| *name != "plugin").map(|(name, value)| (name.clone(), value.clone()));
    Some(Chosen { name, options: options.collect() })
}

/// Paths in the environment start where the command runs, and those in the config next to it.
fn output_file(
    format: Format,
    options: &Value,
    env: &HashMap<String, String>,
    root: &Path,
    directory: &Path,
    shard: Option<Shard>,
) -> Option<PathBuf> {
    let from_env = |what: &str| env.get(&format!("PLAYWRIGHT_{}_OUTPUT_{what}", format.name())).filter(|value| !value.is_empty());
    let from_options = |name: &str| options[name].as_str();
    if format == Format::Html {
        let from_env = html::from_env(env, &["PLAYWRIGHT_HTML_OUTPUT_DIR", "PLAYWRIGHT_HTML_REPORT"]);
        let folder = from_env.map(|folder| directory.join(folder));
        let folder = folder.unwrap_or_else(|| root.join(from_options("outputFolder").unwrap_or("playwright-report")));
        return Some(folder.join("index.html"));
    }
    if let Some(file) = from_env("FILE") {
        return Some(directory.join(file));
    }
    if let Some(file) = from_options("outputFile") {
        return Some(root.join(file));
    }
    let given = from_env("DIR").map(|folder| directory.join(folder));
    let given = given.or_else(|| from_options("outputDir").map(|folder| root.join(folder)));
    let name = from_env("NAME").map(String::as_str).or_else(|| from_options("fileName"));
    if format == Format::Blob {
        let package = root.ancestors().find(|folder| folder.join("package.json").is_file());
        let folder = given.unwrap_or_else(|| package.unwrap_or(directory).join("blob-report"));
        let part = shard.map(|Shard { current, total }| format!("-{current:0>width$}", width = total.to_string().len()));
        return Some(folder.join(name.map_or_else(|| format!("report{}.zip", part.unwrap_or_default()), str::to_owned)));
    }
    Some(given.unwrap_or_else(|| root.to_owned()).join(name?))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn read(option: &Value, env: &[(&str, &str)]) -> Reporters {
        let env = env.iter().map(|(name, value)| ((*name).to_owned(), (*value).to_owned())).collect();
        Reporters::read(option, &env, Path::new("/project"), Path::new("/here"), None)
    }

    #[test]
    fn shows_a_list_unless_told_otherwise() {
        assert_eq!(read(&Value::Null, &[]).screen, Screen::List);
        assert_eq!(read(&json!([["dot"], ["github"]]), &[]).screen, Screen::Dot);
        assert_eq!(read(&json!("null"), &[]).screen, Screen::Nothing);
        assert_eq!(read(&json!([["junit", { "outputFile": "a.xml" }]]), &[]).screen, Screen::List);
        assert_eq!(read(&json!("json"), &[]).screen, Screen::Nothing);
    }

    #[test]
    fn knows_a_plugin_from_a_reporter_of_playwright() {
        let ours = json!(["dot", { "plugin": "./tools/slack.mjs", "channel": "#tests" }, ["./reporter.ts", { "a": 1 }]]);
        let given = read(&ours, &[]);
        let options = Map::from_iter([("channel".to_owned(), "#tests".into())]);
        assert_eq!(given.plugins, [Chosen { name: "./tools/slack.mjs".into(), options }]);
        assert_eq!((given.screen, given.elsewhere), (Screen::Dot, vec![("./reporter.ts".to_owned(), json!({ "a": 1 }))]));
        assert_eq!(read(&json!({ "plugin": "slack" }), &[]).plugins[0].name, "slack");
    }

    #[test]
    fn finds_where_to_write() {
        let file = |options: Value, env: &[(&str, &str)]| read(&json!([["json", options]]), env).documents.remove(0).file;
        assert_eq!(file(json!({}), &[]), None);
        assert_eq!(file(json!({ "outputFile": "out/a.json" }), &[]), Some("/project/out/a.json".into()));
        let env = [("PLAYWRIGHT_JSON_OUTPUT_FILE", "b.json")];
        assert_eq!(file(json!({ "outputFile": "out/a.json" }), &env), Some("/here/b.json".into()));
        assert_eq!(file(json!({}), &[("PLAYWRIGHT_JSON_OUTPUT_NAME", "c.json")]), Some("/project/c.json".into()));
    }

    #[test]
    fn puts_the_page_where_playwright_does() {
        let file = |options: Value, env: &[(&str, &str)]| read(&json!([["html", options]]), env).documents.remove(0).file;
        assert_eq!(file(Value::Null, &[]), Some("/project/playwright-report/index.html".into()));
        assert_eq!(file(json!({ "outputFolder": "out" }), &[]), Some("/project/out/index.html".into()));
        let env = [("PLAYWRIGHT_HTML_OUTPUT_DIR", "there")];
        assert_eq!(file(json!({ "outputFolder": "out" }), &env), Some("/here/there/index.html".into()));
        assert_eq!(file(Value::Null, &[("PLAYWRIGHT_HTML_REPORT", "old")]), Some("/here/old/index.html".into()));
        assert_eq!(read(&json!("html"), &[]).screen, Screen::List);
    }

    #[test]
    fn finds_where_blobs_go() {
        let file = |options: Value, shard: Option<Shard>| {
            let reporter = json!([["blob", options]]);
            Reporters::read(&reporter, &HashMap::new(), Path::new("/project"), Path::new("/here"), shard).documents.remove(0).file
        };
        assert_eq!(file(json!({}), None), Some("/here/blob-report/report.zip".into()));
        assert_eq!(
            file(json!({ "outputDir": "a" }), Some(Shard { current: 2, total: 10 })),
            Some("/project/a/report-02.zip".into())
        );
        assert_eq!(file(json!({ "outputFile": "b/c.zip" }), None), Some("/project/b/c.zip".into()));
    }
}
