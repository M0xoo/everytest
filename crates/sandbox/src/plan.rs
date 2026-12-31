//! Shows what a run would do, and starts nothing.

use std::fmt::Write;

use serde_json::{Map, Value};

use crate::recipe::{Recipe, Service, When};

/// What `recipe` says, one line for each thing in the order it starts, and whether nothing is missing. `is_set` tells whether a variable has a value.
pub fn plan(recipe: &Recipe, is_set: impl Fn(&str) -> bool) -> (String, bool) {
    let mut lines: Vec<(&str, String)> = Vec::new();
    if let Some(machine) = &recipe.machine {
        lines.push(("machine", with(&machine.plugin, &machine.options)));
    }
    for service in &recipe.services {
        if let Service::Plugin { name, plugin, options } = service {
            lines.push(("service", format!("{name}: {}", with(plugin, options))));
        }
    }
    for setup in &recipe.setup {
        let when = match &setup.when {
            When::Always => "in every run".to_owned(),
            When::Changed(files) => format!("once, and again when {} changes", files.join(" or ")),
        };
        lines.push(("setup", format!("{}  ({when})", setup.run)));
    }
    for service in &recipe.services {
        if let Service::Command { name, app } = service {
            lines.push(("service", format!("{name}: {}  (until {} answers)", app.run, app.ready)));
        }
    }
    if let Some(app) = &recipe.app {
        lines.push(("app", format!("{}  (until {} answers)", app.run, app.ready)));
    }
    for (name, value) in &recipe.env {
        lines.push(("env", format!("{name}={value}")));
    }
    let mut is_complete = true;
    for name in &recipe.secrets {
        let is_there = is_set(name);
        is_complete &= is_there;
        lines.push(("secret", if is_there { format!("{name}  (is set)") } else { format!("{name}  ✗ is not set here") }));
    }
    for need in &recipe.needs {
        let with = need.with.as_ref().map(|with| format!(" with {with}")).unwrap_or_default();
        lines.push(("needs", format!("{} on {}{with}  (not followed yet)", need.tests, need.system.name())));
    }
    let mut text = String::new();
    for (what, line) in lines {
        let _ = writeln!(text, "  {what:<8} {line}");
    }
    (text, is_complete)
}

/// A plugin and what it is told.
fn with(plugin: &str, options: &Map<String, Value>) -> String {
    let options: Vec<_> = options.iter().map(|(name, value)| format!("{name}: {value}")).collect();
    if options.is_empty() { plugin.to_owned() } else { format!("{plugin}, with {}", options.join(", ")) }
}

#[cfg(test)]
mod tests {
    use serde_json::Map;

    use crate::recipe::{App, Machine, Recipe, Service, Setup, When};

    use super::plan;

    #[test]
    fn shows_names_of_secrets_and_what_is_missing() {
        let recipe = Recipe {
            machine: Some(Machine {
                plugin: "vm".to_owned(),
                options: [("memory".to_owned(), 4096.into())].into_iter().collect(),
            }),
            services: vec![
                Service::Command {
                    name: "queue".to_owned(),
                    app: App { run: "node queue.mjs".to_owned(), ready: "http://localhost:4000".to_owned(), within: 60_000 },
                },
                Service::Plugin { name: "db".to_owned(), plugin: "./db.mjs".to_owned(), options: Map::new() },
            ],
            setup: vec![Setup { run: "npm ci".to_owned(), when: When::Changed(vec!["package-lock.json".to_owned()]) }],
            app: Some(App { run: "npm run dev".to_owned(), ready: "http://localhost:3000".to_owned(), within: 60_000 }),
            secrets: vec!["ONE".to_owned(), "TWO".to_owned()],
            ..Recipe::default()
        };
        let expected = "  machine  vm, with memory: 4096
  service  db: ./db.mjs
  setup    npm ci  (once, and again when package-lock.json changes)
  service  queue: node queue.mjs  (until http://localhost:4000 answers)
  app      npm run dev  (until http://localhost:3000 answers)
  secret   ONE  (is set)
  secret   TWO  ✗ is not set here
";
        assert_eq!(plan(&recipe, |name| name == "ONE"), (expected.to_owned(), false));
        assert!(plan(&recipe, |_| true).1);
    }
}
