//! Translates Playwright test files, written in TypeScript or JavaScript, into EveryTest's own language.

mod for_node;
mod jsx;
pub mod outline;
mod plain;
mod translate;

pub use for_node::WrittenOut;
pub use plain::function_for_page;

use std::{cell::Cell, collections::HashSet, path::Path};

use everytest_language::{Module, Name, Position};
use oxc_allocator::Allocator;
use oxc_parser::Parser;
use oxc_span::SourceType;

/// What the name of something begins with that a file reads as a member of `globalThis`.
pub const GLOBAL: &str = "globalThis.";

/// What comes before the names of functions of `process`.
pub const OF_PROCESS: &str = "process.";

/// A file in EveryTest's language, with what it expects from its surroundings.
#[derive(Debug, Default)]
pub struct Translation {
    pub module: Module,
    /// What the language has no words for. Such a file cannot run.
    pub obstacles: Vec<Obstacle>,
    /// Names the file uses without declaring them.
    pub globals: Vec<(Name, Position)>,
    /// Functions called as members of something. Those of `process` are there with that before their name too.
    pub methods: Vec<(Name, Position)>,
    /// Everything the file gives a name to, functions of objects and classes included.
    pub declared: HashSet<Name>,
}

#[derive(Debug, Clone)]
pub struct Obstacle {
    pub at: Position,
    pub what: String,
}

/// Why a file is not a program at all.
#[derive(Debug, Clone)]
pub struct SyntaxError {
    pub at: Position,
    pub message: String,
}

/// Translates the file called `path`, whose name says whether it holds types.
pub fn translate(source: &str, path: &Path) -> Result<Translation, SyntaxError> {
    let kind = SourceType::from_path(path).unwrap_or_else(|_| SourceType::ts());
    translate_as(source, kind, &[])
}

/// Translates TypeScript that was made from something else. `origins` says where each of its lines came from.
pub fn translate_from(source: &str, origins: &[Position]) -> Result<Translation, SyntaxError> {
    translate_as(source, SourceType::ts(), origins)
}

fn translate_as(source: &str, kind: SourceType, origins: &[Position]) -> Result<Translation, SyntaxError> {
    thread_local! {
        /// Threads that read files at the same time wait for each other when each asks the system for new memory.
        static MEMORY: Cell<Allocator> = Cell::default();
    }
    let mut allocator = MEMORY.take();
    let translation = translate_in(&allocator, source, kind, origins);
    allocator.reset();
    MEMORY.set(allocator);
    translation
}

fn translate_in(allocator: &Allocator, source: &str, kind: SourceType, origins: &[Position]) -> Result<Translation, SyntaxError> {
    let parsed = Parser::new(allocator, source, kind).parse();
    let lines = translate::Lines::new(source, origins);
    if let Some(problem) = parsed.diagnostics.iter().next() {
        let offset = problem.labels.first().map_or(0, |label| label.offset() as usize);
        return Err(SyntaxError { at: lines.position(offset), message: problem.message.to_string() });
    }
    Ok(translate::program(&parsed.program, lines))
}

/// The file called `path` for Node to read. Nothing, if that is not possible.
pub fn for_node(source: &str, path: &Path) -> Option<WrittenOut> {
    let kind = SourceType::from_path(path).unwrap_or_else(|_| SourceType::ts());
    for_node::written_out(source, kind)
}

#[cfg(test)]
mod tests;
