//! `machines.yml`: where runs can go, and how to get there.

use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
};

use everytest_engine::{Error, Result};
use everytest_maestro::yaml::{self, Kind, Node};
use serde_json::{Map, Value};

pub const FILE: &str = "machines.yml";

/// How a machine is reached.
#[derive(Debug, Clone, PartialEq)]
pub enum Connection {
    /// A command of this computer that takes one more argument: a line for the shell of the machine.
    Command(String),
    Plugin {
        plugin: String,
        options: Map<String, Value>,
    },
    /// This computer. Programs there see only these variables.
    Here(HashMap<String, String>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Machine {
    pub name: String,
    pub connection: Connection,
    /// Whether it is said to run Windows.
    pub is_windows: bool,
}

/// The machines that `--on` can mean, in the order to try them.
#[derive(Debug, PartialEq)]
pub struct Place {
    pub machines: Vec<Machine>,
    /// Where `machines.yml` is, if it names them.
    pub file: Option<PathBuf>,
}

/// Finds what `--on` names: a group of `machines.yml`, or an address such as `ssh://build-box`.
pub fn find(on: &str, directory: &Path) -> Result<Place> {
    if let Some((plugin, host)) = on.split_once("://") {
        return Ok(Place { machines: vec![machine(host, plugin, host)], file: None });
    }
    let Some(file) = file(directory) else {
        return Err(Error::Setup(format!(
            "there is no {FILE} here or in a folder above that says what \"{on}\" is. It could be\n\n    {on}:\n      machines:\n        \
             linux: {{ ssh: build-box }}\n\n  An address needs no file: --on ssh://build-box"
        )));
    };
    let machines = content(&file)?;
    let machines = read(&machines, on).map_err(|problem| Error::Setup(format!("{}{problem}", file.display())))?;
    Ok(Place { machines, file: Some(file) })
}

/// Whether `machines.yml` has a group called `on`.
pub fn names(on: &str, directory: &Path) -> Result<bool> {
    let Some(file) = file(directory) else { return Ok(false) };
    let groups = groups(&content(&file)?).map_err(|problem| Error::Setup(format!("{}{problem}", file.display())))?;
    Ok(groups.iter().any(|(name, _)| name.text() == Some(on)))
}

/// The `machines.yml` of `directory`, or of the closest folder above.
fn file(directory: &Path) -> Option<PathBuf> {
    directory.ancestors().map(|folder| folder.join(FILE)).find(|file| file.is_file())
}

fn content(file: &Path) -> Result<String> {
    fs::read_to_string(file).map_err(|source| Error::Io { context: format!("cannot read {}", file.display()), source })
}

/// A machine that a plugin reaches by its address alone.
fn machine(name: &str, plugin: &str, host: &str) -> Machine {
    let options = Map::from_iter([("host".to_owned(), host.into())]);
    Machine { name: name.to_owned(), connection: Connection::Plugin { plugin: plugin.to_owned(), options }, is_windows: false }
}

fn groups(text: &str) -> std::result::Result<Vec<(Node, Node)>, String> {
    let documents = yaml::read(text).map_err(|error| format!(":{}: {}", error.at.line, error.message))?;
    Ok(documents.first().map(|document| document.entries().to_vec()).unwrap_or_default())
}

fn read(text: &str, on: &str) -> std::result::Result<Vec<Machine>, String> {
    let at = |node: &Node, problem: String| format!(":{}: {problem}", node.at.line);
    let groups = groups(text)?;
    let Some((_, group)) = groups.iter().find(|(name, _)| name.text() == Some(on)) else {
        let known: Vec<_> = groups.iter().filter_map(|(name, _)| name.text()).collect();
        return Err(format!(" has no \"{on}\"; it has {}", known.join(", ")));
    };
    if let Some(cloud) = group.get("cloud") {
        return Err(at(cloud, "EveryTest cannot get machines from a cloud yet, only reach those you have".to_owned()));
    }
    let connection = group.get("connection");
    let Some(machines) = group.get("machines") else {
        return match connection {
            Some(connection) => Ok(vec![Machine { name: on.to_owned(), connection: reach(connection, on)?, is_windows: false }]),
            None => Err(at(group, format!("\"{on}\" needs `machines` or a `connection`"))),
        };
    };
    let kinds = machines.entries();
    // What does not say what it needs runs on Linux.
    let kind = kinds.iter().find(|(kind, _)| kind.text() == Some("linux")).or(kinds.first());
    let Some((kind, places)) = kind else {
        return Err(at(machines, "`machines` has to be like `linux: { ssh: build-box }`".to_owned()));
    };
    if let Some((other, _)) = kinds.iter().find(|(kind, _)| !matches!(kind.text(), Some("linux" | "mac" | "windows"))) {
        return Err(at(other, "what `machines` has must be called `linux`, `mac` or `windows`".to_owned()));
    }
    let is_windows = kind.text() == Some("windows");
    let places = if places.items().is_empty() { std::slice::from_ref(places) } else { places.items() };
    let read_place = |place: &Node| {
        if let Some(name) = place.text().or_else(|| place.get("name")?.text()) {
            let connection = match connection {
                Some(connection) => reach(connection, name)?,
                None => machine(name, "ssh", name).connection,
            };
            return Ok(Machine { name: name.to_owned(), connection, is_windows });
        }
        match place.entries() {
            [(plugin, host)] if plugin.text() != Some("type") && plugin.text() != Some("plugin") => {
                match (plugin.text(), host.text()) {
                    (Some(plugin), Some(host)) => Ok(Machine { is_windows, ..machine(host, plugin, host) }),
                    _ => Err(at(place, "a machine has to be like `{ ssh: build-box }`".to_owned())),
                }
            }
            _ if place.get("type").is_some() || place.get("plugin").is_some() => {
                Err(at(place, "EveryTest cannot rent machines yet, only reach those you have".to_owned()))
            }
            _ => Err(at(place, "a machine has to be like `{ ssh: build-box }` or `{ name: build-box }`".to_owned())),
        }
    };
    places.iter().map(read_place).collect()
}

/// The only document in `text`, as JSON has it. An error begins with its line.
pub fn read_yaml(text: &str) -> std::result::Result<Value, String> {
    let documents = yaml::read(text).map_err(|error| format!(":{}: {}", error.at.line, error.message))?;
    Ok(documents.first().map_or(Value::Null, |document| json(document, "{name}")))
}

/// Reads a `connection` for the machine called `name`.
fn reach(connection: &Node, name: &str) -> std::result::Result<Connection, String> {
    let filled = |text: &str| text.replace("{name}", name);
    if let Some(command) = connection.get("command").and_then(Node::text) {
        return Ok(Connection::Command(filled(command)));
    }
    let Some(plugin) = connection.get("plugin").and_then(Node::text) else {
        return Err(format!(":{}: a connection has to be like `{{ command: \"…\" }}` or `{{ plugin: … }}`", connection.at.line));
    };
    let options = connection.entries().iter().filter_map(|(key, value)| Some((key.text()?, value)));
    let options = options.filter(|(key, _)| *key != "plugin").map(|(key, value)| (key.to_owned(), json(value, name))).collect();
    Ok(Connection::Plugin { plugin: plugin.to_owned(), options })
}

fn json(node: &Node, name: &str) -> Value {
    match &node.kind {
        Kind::Scalar(text, is_plain) => match text.as_str() {
            _ if node.is_nothing() => Value::Null,
            "true" if *is_plain => true.into(),
            "false" if *is_plain => false.into(),
            number if *is_plain && number.parse::<serde_json::Number>().is_ok() => {
                number.parse::<serde_json::Number>().map_or(Value::Null, Value::Number)
            }
            text => text.replace("{name}", name).into(),
        },
        Kind::List(items) => items.iter().map(|item| json(item, name)).collect(),
        Kind::Map(entries) => {
            let entries = entries.iter().filter_map(|(key, value)| Some((key.text()?.to_owned(), json(value, name))));
            Value::Object(entries.collect())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = r#"
office:
  machines:
    mac: { ssh: office-mac.local }
    linux: [{ ssh: build-box }, { ssh: me@other:2222 }]
tunnel:
  machines: { windows: pc }
  connection: { plugin: ./tools/tunnel.mjs, host: "{name}.our-net", port: 7 }
mini:
  connection: { command: "tailscale ssh ci@{name}" }
team:
  cloud: aws
"#;

    fn plugin(machine: &Machine) -> (&str, String) {
        let Connection::Plugin { plugin, options } = &machine.connection else { panic!("not a plugin") };
        (plugin, Value::Object(options.clone()).to_string())
    }

    #[test]
    fn reads_every_way_to_name_a_machine() {
        let office = read(TEXT, "office").unwrap();
        assert_eq!(
            office.iter().map(plugin).collect::<Vec<_>>(),
            [("ssh", r#"{"host":"build-box"}"#.to_owned()), ("ssh", r#"{"host":"me@other:2222"}"#.to_owned())]
        );
        let tunnel = read(TEXT, "tunnel").unwrap();
        assert_eq!(plugin(&tunnel[0]), ("./tools/tunnel.mjs", r#"{"host":"pc.our-net","port":7}"#.to_owned()));
        assert!(tunnel[0].is_windows);
        assert_eq!(read(TEXT, "mini").unwrap()[0].connection, Connection::Command("tailscale ssh ci@mini".to_owned()));
        assert_eq!(plugin(&find("ssh://me@box:22", Path::new("/")).unwrap().machines[0]).1, r#"{"host":"me@box:22"}"#);
    }

    #[test]
    fn knows_which_groups_a_file_has() {
        let folder = std::env::temp_dir().join(format!("everytest-machines-{}", std::process::id()));
        let inside = folder.join("app");
        fs::create_dir_all(&inside).unwrap();
        assert!(!names("office", &inside).unwrap());
        fs::write(folder.join(FILE), TEXT).unwrap();
        assert!(names("office", &inside).unwrap() && names("team", &inside).unwrap());
        assert!(!names("everytest", &inside).unwrap());
        fs::write(folder.join(FILE), "a: [").unwrap();
        assert!(names("office", &inside).unwrap_err().to_string().contains(FILE));
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn says_what_is_wrong() {
        assert_eq!(read(TEXT, "ofice").unwrap_err(), " has no \"ofice\"; it has office, tunnel, mini, team");
        assert!(read(TEXT, "team").unwrap_err().starts_with(":12: "));
        assert!(read("a:\n  machines:\n    ubuntu: { ssh: box }", "a").unwrap_err().starts_with(":3: "));
        assert!(read("a:\n  machines:\n    linux: { type: m8i.xlarge, up-to: 6 }", "a").unwrap_err().contains("rent"));
    }
}
