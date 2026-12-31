//! Which image a container is made of, and what it may use. Nothing is without a limit, also if nobody names one.

use serde_json::{Map, Value};

#[derive(Debug, PartialEq)]
pub struct Options {
    pub image: String,
    pub processors: u64,
    /// In MB.
    pub memory: u64,
    /// How many programs and threads at once.
    pub processes: u64,
    /// How long it may run at most.
    pub minutes: u64,
    pub has_network: bool,
    /// A container that was kept.
    pub from: Option<String>,
}

/// All of them, for people.
pub const ALL: [(&str, &str); 7] = [
    ("image", "What the container is made of, like node:24. It needs sh, tar and gzip"),
    ("processors", "How many, 2 if nobody says"),
    ("memory", "In MB, 2048 if nobody says"),
    ("processes", "How many programs and threads at once, 4096 if nobody says"),
    ("minutes", "How long it may run, 60 if nobody says"),
    ("network", "`on` or `off`"),
    ("from", "The name of a container that was kept"),
];

impl Options {
    /// Refuses what it cannot hold: a limit that nobody holds is worse than none.
    pub fn read(options: &Map<String, Value>) -> Result<Self, String> {
        if let Some(name) = options.keys().find(|name| ALL.iter().all(|(known, _)| known != name)) {
            return Err(format!("this sandbox has no option `{name}`; it has {}", ALL.map(|(name, _)| name).join(", ")));
        }
        let number = |name: &str, least: u64, most: u64, usual: u64| match options.get(name) {
            None => Ok(usual),
            Some(value) => {
                let number = value.as_u64().filter(|number| (least..=most).contains(number));
                number.ok_or_else(|| format!("`{name}` has to be a whole number from {least} to {most}, not {value}"))
            }
        };
        // One that begins with `-` would be an option of Docker.
        let image = options.get("image").and_then(Value::as_str).filter(|image| !image.is_empty() && !image.starts_with('-'));
        let image = image.ok_or("a container needs an image, like `machine: { plugin: container, image: \"node:24\" }`")?;
        let has_network = match options.get("network") {
            None => true,
            Some(value) => match value.as_str().or_else(|| value.as_bool().map(|is_on| if is_on { "on" } else { "off" })) {
                Some("on") => true,
                Some("off") => false,
                _ => {
                    return Err(
                        "`network` of a container has to be `on`, which reaches all that this computer reaches, or `off`. \
                                The sandbox `vm` can also keep it to the internet, or to some hosts"
                            .into(),
                    );
                }
            },
        };
        let from = match options.get("from") {
            None => None,
            Some(name) => Some(name.as_str().filter(|name| is_name(name)).ok_or("`from` has to be the name of a kept sandbox")?),
        };
        Ok(Self {
            image: image.to_owned(),
            processors: number("processors", 1, 1024, 2)?,
            memory: number("memory", 256, 1024 * 1024, 2048)?,
            processes: number("processes", 64, 1024 * 1024, 4096)?,
            minutes: number("minutes", 1, 24 * 60, 60)?,
            has_network,
            from: from.map(str::to_owned),
        })
    }
}

/// Whether it can be the tag of an image.
pub fn is_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && !name.starts_with('-')
        && name.chars().all(|letter| letter.is_ascii_alphanumeric() || letter == '-')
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
        let options = read(json!({ "image": "node:24", "memory": 1024, "network": "off", "from": "a-1" })).unwrap();
        assert_eq!((&*options.image, options.memory, options.has_network), ("node:24", 1024, false));
        assert_eq!((options.processors, options.processes, options.minutes), (2, 4096, 60));
        assert!(!read(json!({ "image": "a", "network": false })).unwrap().has_network);
    }

    #[test]
    fn refuses_what_it_cannot_hold() {
        for (options, part) in [
            (json!({}), "needs an image"),
            (json!({ "image": "--privileged" }), "needs an image"),
            (json!({ "image": "a", "disk": 500 }), "no option `disk`"),
            (json!({ "image": "a", "network": ["npmjs.org"] }), "or to some hosts"),
            (json!({ "image": "a", "network": "internet" }), "`on`"),
            (json!({ "image": "a", "memory": "2 GB" }), "not \"2 GB\""),
            (json!({ "image": "a", "from": "../other" }), "`from`"),
            (json!({ "image": "a", "imag": "b" }), "no option `imag`"),
        ] {
            let problem = read(options).unwrap_err();
            assert!(problem.contains(part), "{problem}");
        }
    }
}
