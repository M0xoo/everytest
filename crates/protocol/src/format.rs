//! What a plugin for another format of test files does: it says which files are its own, and writes each as TypeScript.

use std::{collections::BTreeMap, path::PathBuf};

use serde::{Deserialize, Serialize};

/// What it has among the `kinds` of its manifest.
pub const KIND: &str = "format";

/// The action that picks files, asked once before the tests are looked for.
pub const CLAIMS: &str = "claims";

/// The action that writes one of them as a test file.
pub const TRANSLATE: &str = "translate";

/// The action that answers with what the written files can import as `format:<name>`. It may be missing.
pub const MODULES: &str = "modules";

/// Every file of the project that git does not ignore.
#[derive(Debug, Serialize, Deserialize)]
pub struct Offered {
    pub files: Vec<PathBuf>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Claimed {
    /// As they were offered.
    pub files: Vec<PathBuf>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Original {
    pub file: PathBuf,
    pub source: String,
    /// Whether another file wants it. It needs no test of its own then.
    pub imported: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Written {
    /// A test file in TypeScript.
    pub code: String,
    /// The line of the original that each line of `code` stands for.
    pub lines: Vec<u32>,
    /// How many tests it declares.
    pub tests: usize,
    /// Files in this format that `code` imports. Each is translated as well.
    pub imports: Vec<PathBuf>,
    /// Other files that went into it.
    pub read: Vec<PathBuf>,
    /// What is wrong with the original. Nothing runs if there is anything.
    pub errors: Vec<Mistake>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Mistake {
    pub message: String,
    #[serde(default)]
    pub line: u32,
    #[serde(default)]
    pub column: u32,
}

pub type Modules = BTreeMap<String, String>;
