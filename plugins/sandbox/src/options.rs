//! How large a machine is and what it may do.

use serde_json::{Map, Value};

use crate::network::Reach;

#[derive(Debug, PartialEq)]
pub struct Options {
    pub processors: u64,
    /// In MB.
    pub memory: u64,
    /// In MB, for what this machine writes.
    pub disk: u64,
    pub network: Reach,
    /// In MB.
    pub may_leave: Option<u64>,
    /// A machine that was kept.
    pub from: Option<String>,
}

const NAMES: [&str; 6] = ["processors", "memory", "disk", "network", "may-leave", "from"];

impl Options {
    /// Refuses what it does not know: a limit that nobody holds is worse than none.
    pub fn read(options: &Map<String, Value>) -> Result<Self, String> {
        if let Some(name) = options.keys().find(|name| !NAMES.contains(&name.as_str())) {
            return Err(format!("this sandbox has no option `{name}`; it has {}", NAMES.join(", ")));
        }
        let number = |name: &str, least: u64, most: u64| match options.get(name) {
            None => Ok(None),
            Some(value) => {
                let number = value.as_u64().filter(|number| (least..=most).contains(number));
                number.map(Some).ok_or_else(|| format!("`{name}` has to be a whole number from {least} to {most}, not {value}"))
            }
        };
        let from = match options.get("from") {
            None => None,
            Some(name) => Some(name.as_str().filter(|name| is_name(name)).ok_or("`from` has to be the name of a kept sandbox")?),
        };
        Ok(Self {
            processors: number("processors", 1, 32)?.unwrap_or(2),
            memory: number("memory", 256, 1024 * 1024)?.unwrap_or(2048),
            disk: number("disk", 256, 1024 * 1024)?.unwrap_or(16 * 1024),
            network: Reach::read(options.get("network"))?,
            may_leave: number("may-leave", 0, 1024 * 1024)?,
            from: from.map(str::to_owned),
        })
    }
}

/// Whether it can be the name of a folder, and only of one right here.
pub fn is_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= 64 && name.chars().all(|letter| letter.is_ascii_alphanumeric() || letter == '-')
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn read(options: Value) -> Result<Options, String> {
        Options::read(options.as_object().unwrap())
    }

    #[test]
    fn reads_options() {
        let options = read(json!({ "memory": 1024, "network": "off", "from": "a-1" })).unwrap();
        assert_eq!((options.processors, options.memory, options.from.as_deref()), (2, 1024, Some("a-1")));
        assert_eq!(options.network, Reach::Hosts(Vec::new()));
    }

    #[test]
    fn refuses_what_it_cannot_hold() {
        for (options, part) in [
            (json!({ "procesors": 2 }), "processors, memory"),
            (json!({ "processors": 0 }), "from 1 to 32"),
            (json!({ "memory": "2 GB" }), "not \"2 GB\""),
            (json!({ "from": "../other" }), "`from`"),
            (json!({ "network": "of" }), "`network`"),
        ] {
            let problem = read(options).unwrap_err();
            assert!(problem.contains(part), "{problem}");
        }
    }
}
