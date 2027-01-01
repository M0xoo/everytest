//! Translates Maestro's flows, written in YAML, into EveryTest's own language. A flow becomes TypeScript first, as its
//! expressions are JavaScript already.

mod fields;
mod script;
mod text;
mod workspace;
mod write;
pub mod yaml;

use std::path::Path;

use everytest_playwright::{SyntaxError, Translation};
pub use workspace::{Workspace, workspace};

/// The module that has Maestro's commands.
pub const COMMANDS: &str = "everytest/maestro";
/// What comes before the path of a script when a flow imports it.
pub const SCRIPT: &str = "script:";

/// Whether a file is a flow by its name.
pub fn is_flow(path: &Path) -> bool {
    path.extension().is_some_and(|extension| extension == "yaml" || extension == "yml")
}

/// Translates a flow. `is_known` tells the names that JavaScript itself has.
pub fn flow(source: &str, path: &Path, is_known: impl Fn(&str) -> bool) -> Result<Translation, SyntaxError> {
    let documents = yaml::read(source)?;
    let name = path.file_stem().unwrap_or_default().to_string_lossy();
    let folder = path.parent().unwrap_or(Path::new(""));
    let without = write::flow(&documents, &name, folder, &[])?;
    let translated = everytest_playwright::translate_from(&without.text, &without.origins)?;
    let free = free_names(&translated, is_known);
    if free.is_empty() {
        return Ok(translated);
    }
    let written = write::flow(&documents, &name, folder, &free)?;
    everytest_playwright::translate_from(&written.text, &written.origins)
}

/// Translates a script that a flow runs.
pub fn script(source: &str, path: &Path, is_known: impl Fn(&str) -> bool) -> Result<Translation, SyntaxError> {
    let translated = everytest_playwright::translate(&script::wrapped(source, &[]), path)?;
    let free = free_names(&translated, is_known);
    if free.is_empty() {
        return Ok(translated);
    }
    everytest_playwright::translate(&script::wrapped(source, &free), path)
}

/// The names nobody declares, which stand for variables of the flow.
fn free_names(translated: &Translation, is_known: impl Fn(&str) -> bool) -> Vec<String> {
    let mut names: Vec<_> = translated.globals.iter().map(|(name, _)| name.to_string()).filter(|name| !is_known(name)).collect();
    names.sort();
    names.dedup();
    names
}

#[cfg(test)]
mod tests;
