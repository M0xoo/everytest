//! `cypress run` has options of its own. In a Cypress project `everytest check` takes them as they are, so that only the
//! command changes.

use std::{
    ffi::OsString,
    path::{Path, PathBuf},
};

use everytest_engine::{Error, Result};
use serde_json::{Map, Value, json};

/// What a command line for Cypress means here.
#[derive(Debug, Default, PartialEq)]
pub struct Meant {
    pub args: Vec<OsString>,
    /// Where the project is, if the command line says so.
    pub directory: Option<PathBuf>,
    /// What to tell somebody who expects more of an option.
    pub notes: Vec<String>,
}

/// Those of Cypress that take a value and have a short name.
const SHORT: &[(&str, &str)] = &[
    ("-b", "--browser"),
    ("-c", "--config"),
    ("-C", "--config-file"),
    ("-e", "--env"),
    ("-k", "--key"),
    ("-o", "--reporter-options"),
    ("-p", "--port"),
    ("-P", "--project"),
    ("-r", "--reporter"),
    ("-s", "--spec"),
    ("-t", "--tag"),
];

/// The words after `check`, if they are for a Cypress project.
pub fn meant(
    words: &[OsString],
    directory: &Path,
    has_key: bool,
    is_cypress: impl Fn(&Path, Option<&Path>) -> bool,
) -> Result<Option<Meant>> {
    let Some(words) = words.iter().map(|word| word.to_str()).collect::<Option<Vec<_>>>() else { return Ok(None) };
    let words = apart(&words);
    let of = |name: &str| words.iter().rev().find(|(one, _)| one == name).and_then(|(_, value)| value.as_deref());
    let project = of("--project").map(|path| directory.join(path)).filter(|path| path.is_dir());
    let root = project.as_deref().unwrap_or(directory);
    let config = of("--config-file").or_else(|| of("--config").filter(|text| !is_setting(text))).map(Path::new);
    // Only Cypress has `--config-file`, and the file may have any name.
    let has_own_name = !is_cypress(root, config);
    if has_own_name && of("--config-file").is_none() {
        return Ok(None);
    }

    let has_key = has_key || of("--key").is_some();
    let mut meant = Meant { directory: project.clone(), ..Meant::default() };
    let mut said = Map::new();
    let (mut idle, mut cloud) = (Vec::new(), Vec::new());
    for (name, value) in &words {
        let text = value.as_deref().unwrap_or_default();
        let mut pass = |name: &str| {
            meant.args.push(name.into());
            meant.args.extend(value.as_ref().map(Into::into));
        };
        match name.as_str() {
            "--env" | "--expose" => drop(said.insert(name[2..].to_owned(), text.into())),
            "--config" if is_setting(text) => drop(said.insert("config".to_owned(), text.into())),
            "--config-file" => {
                pass("--config");
                if has_own_name {
                    said.insert("configFile".to_owned(), text.into());
                }
            }
            "--project" if meant.directory.is_some() => {}
            "--spec" => {
                let files = split(text).into_iter().map(|one| directory.join(one).to_string_lossy().into_owned());
                said.insert("spec".to_owned(), files.collect());
            }
            "--browser" => match text.split(':').next().unwrap_or_default() {
                "chrome" | "chromium" | "electron" => {}
                _ if text.contains(['/', '\\']) => {
                    return Err(Error::Setup(format!("to run in the browser at {text}, set EVERYTEST_CHROMIUM to that path")));
                }
                _ => return Err(Error::Setup(format!("Cypress tests cannot run in {text} yet, only in Chrome and Chromium"))),
            },
            "--reporter" if text == "spec" => meant.args.extend(["--reporter".into(), "list".into()]),
            "--reporter" if is_of_project(root, text) => drop(said.insert("reporter".to_owned(), text.into())),
            "--reporter-options" => drop(said.insert("reporterOptions".to_owned(), text.into())),
            "--component" => drop(said.insert("component".to_owned(), true.into())),
            "--no-exit" => return Err(Error::Setup("--no-exit is not supported: a run always ends".into())),
            "--headless" if words.iter().any(|(one, _)| one == "--headed") => {
                return Err(Error::Setup("give either --headed or --headless, not both".into()));
            }
            // That is how it is here.
            "--e2e" | "--headless" | "--no-runner-ui" | "--posix-exit-codes" => {}
            "--port" | "--runner-ui" => idle.push(name.as_str()),
            "--parallel" | "--key" | "--group" | "--tag" | "--ci-build-id" | "--auto-cancel-after-failures" => {
                cloud.push(name.as_str())
            }
            "--record" if value.is_none() || (text == "true" && has_key) => cloud.push(name.as_str()),
            _ => pass(name),
        }
    }
    if !said.is_empty() {
        meant.args.extend(["--cypress".into(), json!(said).to_string().into()]);
    }
    if !idle.is_empty() {
        meant.notes.push(format!("{} of Cypress: does nothing here.", idle.join(", ")));
    }
    if !cloud.is_empty() {
        let all =
            if cloud.contains(&"--parallel") { " This machine runs all tests; --shard 1/4 gives it a part of them." } else { "" };
        meant.notes.push(format!("{}: nothing is recorded in Cypress Cloud.{all}", cloud.join(", ")));
    }
    Ok(Some(meant))
}

/// What goes to the project's settings, if the option was given.
pub fn settings(given: Option<&str>) -> Option<(String, Value)> {
    Some(("cypress".to_owned(), serde_json::from_str(given?).ok()?))
}

/// Whether a reporter is a file or a package of the project, and none of EveryTest's.
fn is_of_project(root: &Path, name: &str) -> bool {
    name.starts_with('.')
        || root.join(name).is_file()
        || root.ancestors().any(|folder| folder.join("node_modules").join(name).is_dir())
}

fn is_setting(text: &str) -> bool {
    text.starts_with('{') || text.contains('=')
}

/// Options by their long names with their values, and whatever else there is as it was.
fn apart(words: &[&str]) -> Vec<(String, Option<String>)> {
    let mut all = Vec::new();
    let mut words = words.iter().peekable();
    while let Some(&word) = words.next() {
        if word == "--" {
            all.push((word.to_owned(), None));
            all.extend(words.map(|word| (word.to_string(), None)));
            break;
        }
        let (name, value) = match word.split_once('=') {
            Some((name, value)) if name.starts_with("--") => (name, Some(value.to_owned())),
            _ => (word, None),
        };
        // `-x` alone stops after the first failure.
        let is_expose = name == "-x" && words.peek().is_some_and(|next| is_setting(next));
        let name =
            if is_expose { "--expose" } else { SHORT.iter().find(|(short, _)| *short == name).map_or(name, |(_, long)| long) };
        let is_known = SHORT.iter().any(|(_, long)| *long == name)
            || ["--expose", "--group", "--ci-build-id", "--auto-cancel-after-failures"].contains(&name)
            || (name == "--record" && words.peek().is_some_and(|next| ["true", "false", "pictures"].contains(next)));
        let value = if is_known { value.or_else(|| words.next().map(|next| (*next).to_owned())) } else { value };
        all.push((name.to_owned(), value));
    }
    all
}

/// Parts between commas, but for those within braces.
fn split(text: &str) -> Vec<&str> {
    let mut depth = 0;
    text.split(|letter| {
        depth += i32::from(letter == '{') - i32::from(letter == '}');
        letter == ',' && depth == 0
    })
    .map(str::trim)
    .filter(|part| !part.is_empty())
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked(line: &str) -> Result<Option<Meant>> {
        let words: Vec<_> = line.split_whitespace().map(OsString::from).collect();
        meant(&words, Path::new(""), false, |folder, config| config.is_none() || everytest_engine::is_cypress(folder, config))
    }

    fn args(line: &str) -> Vec<String> {
        asked(line).unwrap().unwrap().args.into_iter().map(|arg| arg.into_string().unwrap()).collect()
    }

    #[test]
    fn options_of_cypress() {
        assert_eq!(args("--spec a.cy.js,b/{c,d}.cy.js"), ["--cypress", r#"{"spec":["a.cy.js","b/{c,d}.cy.js"]}"#]);
        assert_eq!(args("-e a=1,b=2 -c video=false"), ["--cypress", r#"{"env":"a=1,b=2","config":"video=false"}"#]);
        assert_eq!(args("--config-file cypress.config.js --headless -b chrome"), ["--config", "cypress.config.js"]);
        assert_eq!(
            args("-C other.config.js -q"),
            ["--config", "other.config.js", "-q", "--cypress", r#"{"configFile":"other.config.js"}"#]
        );
        assert_eq!(args("--reporter spec -q"), ["--reporter", "list", "-q"]);
        assert_eq!(args("-r ./mine.js -o a=1"), ["--cypress", r#"{"reporter":"./mine.js","reporterOptions":"a=1"}"#]);
        assert_eq!(args("--reporter junit"), ["--reporter", "junit"]);
        assert_eq!(args("-x a=1"), ["--cypress", r#"{"expose":"a=1"}"#]);
    }

    #[test]
    fn options_of_everytest() {
        let own = [
            "a.cy.js:3",
            "-x",
            "--grep",
            "shop",
            "--config",
            "cypress.config.js",
            "--record",
            "false",
            "--workers",
            "4",
            "--shard=1/2",
        ];
        assert_eq!(args(&own.join(" ")).join(" "), own.join(" ").replace("--shard=", "--shard "));
    }

    #[test]
    fn component_tests() {
        let meant = asked("--component --config-file react.config.js").unwrap().unwrap();
        assert!(meant.args.iter().any(|one| one.to_string_lossy().contains(r#""component":true"#)));
    }

    #[test]
    fn what_cannot_be() {
        for line in ["--no-exit", "--browser firefox", "-b /opt/chrome", "--headed --headless"] {
            assert!(asked(line).is_err(), "{line}");
        }
    }

    #[test]
    fn what_does_nothing_is_said() {
        let meant = asked("--record --key 123 --parallel --port 8080").unwrap().unwrap();
        assert!(meant.args.is_empty());
        assert_eq!(meant.notes.len(), 2);
        assert!(!meant.notes.join(" ").contains("123"));
    }

    #[test]
    fn another_project() {
        let words = ["--project".into(), "chromium".into()];
        assert_eq!(meant(&words, Path::new(""), false, |_, _| false).unwrap(), None);
    }
}
