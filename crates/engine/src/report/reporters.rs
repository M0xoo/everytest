//! Which reports a run gives, from the `reporter` option of the config or the command line.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

use serde_json::Value;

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
}

impl Format {
    fn name(self) -> &'static str {
        match self {
            Self::Json => "JSON",
            Self::Junit => "JUNIT",
            Self::Html => "HTML",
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

#[derive(Debug, PartialEq)]
pub struct Reporters {
    pub screen: Screen,
    /// Whether failures are marked in the pull request.
    pub github: bool,
    pub documents: Vec<Document>,
    pub unknown: Vec<String>,
}

impl Reporters {
    pub fn read(option: &Value, env: &HashMap<String, String>, root: &Path, directory: &Path) -> Self {
        let given = match option {
            Value::String(name) => vec![(name.clone(), Value::Null)],
            Value::Array(all) => all
                .iter()
                .filter_map(|one| match one {
                    Value::String(name) => Some((name.clone(), Value::Null)),
                    one => Some((one[0].as_str()?.to_owned(), one[1].clone())),
                })
                .collect(),
            _ => Vec::new(),
        };
        let mut reporters = Self { screen: Screen::Nothing, github: false, documents: Vec::new(), unknown: Vec::new() };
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
                _ => {
                    reporters.unknown.push(name);
                    continue;
                }
            };
            let file = output_file(format, &options, env, root, directory);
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

/// Paths in the environment start where the command runs, and those in the config next to it.
fn output_file(format: Format, options: &Value, env: &HashMap<String, String>, root: &Path, directory: &Path) -> Option<PathBuf> {
    let from_env = |what: &str| env.get(&format!("PLAYWRIGHT_{}_OUTPUT_{what}", format.name())).filter(|value| !value.is_empty());
    let from_options = |name: &str| options[name].as_str();
    if let Some(file) = from_env("FILE") {
        return Some(directory.join(file));
    }
    if let Some(file) = from_options("outputFile") {
        return Some(root.join(file));
    }
    if format == Format::Html {
        let folder = from_env("DIR").map(|folder| directory.join(folder));
        let folder = folder.unwrap_or_else(|| root.join(from_options("outputFolder").unwrap_or("playwright-report")));
        return Some(folder.join("index.html"));
    }
    let name = from_env("NAME").map(String::as_str).or_else(|| from_options("fileName"))?;
    let folder = from_env("DIR").map(|folder| directory.join(folder));
    Some(
        folder
            .or_else(|| from_options("outputDir").map(|folder| root.join(folder)))
            .unwrap_or_else(|| root.to_owned())
            .join(name),
    )
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn read(option: &Value, env: &[(&str, &str)]) -> Reporters {
        let env = env.iter().map(|(name, value)| ((*name).to_owned(), (*value).to_owned())).collect();
        Reporters::read(option, &env, Path::new("/project"), Path::new("/here"))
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
        assert_eq!(read(&json!("html"), &[]).screen, Screen::List);
    }
}
