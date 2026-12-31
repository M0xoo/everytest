//! Makes one script for the browser from a test file and everything it imports.
//!
//! Cypress runs tests in the browser, next to the page. A script holds each module as a function; what puts them together is
//! in `compat/cypress/runtime/modules.js`.

mod graph;
mod module;

use std::{
    collections::BTreeMap,
    fmt::Write as _,
    fs, io,
    path::{Path, PathBuf},
};

use graph::Graph;
pub use module::untyped;
use serde_json::json;

/// Writes the script of every entry to `output`, and `index.json`, which says where each is and where its lines come from.
pub fn write(entries: &[PathBuf], output: &Path) -> io::Result<()> {
    let graph = Graph::of(entries);
    let mut index = BTreeMap::new();
    for (number, entry) in entries.iter().enumerate() {
        let (script, places) = script(&graph, entry);
        let name = format!("{number}.js");
        fs::write(output.join(&name), script)?;
        index.insert(entry.to_string_lossy(), json!({ "script": name, "modules": places }));
    }
    fs::write(output.join("index.json"), serde_json::to_vec(&index)?)
}

/// The script, and for each module its file, the line it begins on and its source map.
fn script(graph: &Graph, entry: &Path) -> (String, Vec<serde_json::Value>) {
    let order = graph.reachable(entry);
    let number = |path: &Path| order.iter().position(|known| *known == path);
    let mut text = String::from("__everytest_load({\n");
    let mut line = 2;
    let mut places = Vec::new();
    for (id, path) in order.iter().enumerate() {
        let Some(module) = graph.module(path) else { continue };
        let known: serde_json::Map<_, _> = module
            .imports
            .iter()
            .filter_map(|(asked, found)| Some((asked.clone(), number(found.as_deref()?)?.into())))
            .chain(module.empty.iter().map(|asked| (asked.clone(), false.into())))
            .collect();
        let about = json!({ "file": path, "esm": module.is_esm, "strict": module.is_strict, "imports": known });
        // Its own names may be those it is given, so they live one function further in.
        let _ = writeln!(
            text,
            "{id}: [{about}, function (module, exports, require, __filename, __dirname, process, Buffer, global, __vite_ssr_exports__, __vite_ssr_import__, __vite_ssr_dynamic_import__, __vite_ssr_exportAll__, __vite_ssr_import_meta__) {{ return (function () {{"
        );
        places.push(json!({ "file": path, "line": line + 1, "map": module.map }));
        text.push_str(&module.code);
        text.push_str("\n}).call(this); }],\n");
        line += 3 + module.code.matches('\n').count();
    }
    let _ = writeln!(text, "}}, {});", number(entry).unwrap_or_default());
    (text, places)
}
