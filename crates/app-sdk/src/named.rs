use std::collections::HashMap;

use serde::Deserialize;

/// An option that names one device, or several to choose from.
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum Named {
    One(String),
    Several(Vec<String>),
}

/// The devices a test may have: those of `--device`, or else those that its options name.
pub fn named(env: &HashMap<String, String>, options: Option<Named>) -> Vec<String> {
    let told = env.get("EVERYTEST_DEVICE").map(|told| told.split(',').map(str::trim).filter(|name| !name.is_empty()));
    let told: Vec<_> = told.into_iter().flatten().map(ToOwned::to_owned).collect();
    match options {
        _ if !told.is_empty() => told,
        Some(Named::One(name)) => vec![name],
        Some(Named::Several(names)) => names,
        None => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_command_line_goes_first() {
        let told = |told: &str| HashMap::from([("EVERYTEST_DEVICE".to_owned(), told.to_owned())]);
        let config = || serde_json::from_str::<Named>("\"mine\"").ok();
        assert_eq!(named(&told("a, b"), config()), ["a", "b"]);
        assert_eq!(named(&told(""), config()), ["mine"]);
        assert_eq!(named(&HashMap::new(), serde_json::from_str("[\"a\", \"b\"]").unwrap()), ["a", "b"]);
        assert!(named(&HashMap::new(), None).is_empty());
    }
}
