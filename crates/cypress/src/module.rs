//! One file, written so that a browser can run it as a function.

use std::path::{Path, PathBuf};

use oxc_allocator::Allocator;
use oxc_ast::ast::{Argument, CallExpression, Expression};
use oxc_ast_visit::{Visit, walk};
use oxc_codegen::{Codegen, CodegenOptions};
use oxc_parser::{ParseOptions, Parser};
use oxc_semantic::SemanticBuilder;
use oxc_span::SourceType;
use oxc_transformer::{HelperLoaderMode, TransformOptions, Transformer};
use oxc_transformer_plugins::ModuleRunnerTransform;
use serde_json::{Value, json};

#[derive(Default)]
pub struct Module {
    pub code: String,
    pub map: Value,
    /// Whether it says `import` or `export`.
    pub is_esm: bool,
    /// Whether it sees modules of the older kind as Node does.
    pub is_strict: bool,
    /// What it asks for, and where that was found.
    pub imports: Vec<(String, Option<PathBuf>)>,
    /// What it asks for that its package leaves out of browsers.
    pub empty: Vec<String>,
}

/// What a module asks for, by how it asks.
pub struct Asked {
    pub name: String,
    pub is_import: bool,
}

/// Answers a module that throws `message` when it is loaded, as nothing can be made of the file.
fn broken(message: &str) -> Module {
    Module { code: format!("throw new SyntaxError({});", json!(message)), ..Module::default() }
}

pub fn read(path: &Path) -> (Module, Vec<Asked>) {
    let source = match std::fs::read_to_string(path) {
        Ok(source) => source,
        Err(error) => return (broken(&format!("cannot read {}: {error}", path.display())), Vec::new()),
    };
    match path.extension().and_then(|extension| extension.to_str()) {
        Some("json") => (Module { code: format!("module.exports = {}", source.trim()), ..Module::default() }, Vec::new()),
        Some("js" | "jsx" | "ts" | "tsx" | "mjs" | "cjs" | "mts" | "cts") => translate(&source, path),
        _ => (broken(&format!("EveryTest does not know how to import {}", path.display())), Vec::new()),
    }
}

fn translate(source: &str, path: &Path) -> (Module, Vec<Asked>) {
    let is_typed = path.extension().is_some_and(|extension| extension.to_string_lossy().contains("ts"));
    let kind = SourceType::from_path(path).unwrap_or_default().with_unambiguous(true);
    // JavaScript may have elements in any file.
    let kind = if is_typed { kind } else { kind.with_jsx(true) };
    let allocator = Allocator::default();
    let options = ParseOptions { allow_return_outside_function: true, ..ParseOptions::default() };
    let mut parsed = Parser::new(&allocator, source, kind).with_options(options).parse();
    if let Some(error) = parsed.diagnostics.first() {
        let offset = error.labels.first().map_or(0, |label| label.offset() as usize);
        let line = source.get(..offset).unwrap_or_default().matches('\n').count() + 1;
        return (broken(&format!("{}:{line}: {error}", path.display())), Vec::new());
    }
    let program = &mut parsed.program;
    let is_esm = program.source_type.is_module();
    let is_theirs = path.components().any(|part| part.as_os_str() == "node_modules");
    if is_typed || !is_theirs {
        let mut options = TransformOptions::default();
        options.helper_loader.mode = HelperLoaderMode::Runtime;
        options.decorator.legacy = is_typed;
        let scoping = SemanticBuilder::new().with_enum_eval(true).build(program).semantic.into_scoping();
        let done = Transformer::new(&allocator, path, &options).build_with_scoping(scoping, program);
        if let Some(error) = done.diagnostics.first() {
            return (broken(&format!("{}: {error}", path.display())), Vec::new());
        }
    }
    let mut asked = Requires(Vec::new());
    asked.visit_program(program);
    let mut asked = asked.0;
    if is_esm {
        let scoping = SemanticBuilder::new().build(program).semantic.into_scoping();
        let (imports, later) = ModuleRunnerTransform::new().transform(&allocator, program, scoping);
        let names = imports.into_iter().chain(later).map(|name| name.display().to_string());
        asked.extend(names.map(|name| Asked { name, is_import: true }));
        asked.sort_by(|a, b| a.name.cmp(&b.name));
    }
    let options = CodegenOptions { source_map_path: Some(path.to_owned()), ..CodegenOptions::default() };
    let printed = Codegen::new().with_options(options).build(program);
    // Modules are loaded one inside the other, as a page that waited for them would run its tests too late.
    let code = if is_esm { printed.code.replace("= await __vite_ssr_import__(", "= __vite_ssr_import__(") } else { printed.code };
    let map = printed.map.map_or(Value::Null, |map| map.to_json_string().into());
    let is_strict = path.extension().is_some_and(|extension| extension == "mjs" || extension == "mts");
    (Module { code, map, is_esm, is_strict, ..Module::default() }, asked)
}

/// TypeScript as JavaScript, with a map to its lines. For what is more than types, such as `enum`.
pub fn untyped(source: &str, path: &Path) -> Result<String, String> {
    let allocator = Allocator::default();
    let mut parsed = Parser::new(&allocator, source, SourceType::ts()).parse();
    if let Some(error) = parsed.diagnostics.first() {
        return Err(error.to_string());
    }
    let mut options = TransformOptions::default();
    options.typescript.only_remove_type_imports = true;
    let scoping = SemanticBuilder::new().with_enum_eval(true).build(&parsed.program).semantic.into_scoping();
    let done = Transformer::new(&allocator, path, &options).build_with_scoping(scoping, &mut parsed.program);
    if let Some(error) = done.diagnostics.first() {
        return Err(error.to_string());
    }
    let options = CodegenOptions { source_map_path: Some(path.to_owned()), ..CodegenOptions::default() };
    let printed = Codegen::new().with_options(options).build(&parsed.program);
    let map = printed.map.map(|map| format!("\n//# sourceMappingURL={}", map.to_data_url())).unwrap_or_default();
    Ok(printed.code + &map)
}

struct Requires(Vec<Asked>);

impl<'a> Visit<'a> for Requires {
    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        let (name, given) = match (&call.callee, call.arguments.as_slice()) {
            (Expression::Identifier(name), [Argument::StringLiteral(given)]) => (name.name.as_str(), Some(given)),
            // `require.resolve('x')`, which tells where a file is.
            (Expression::StaticMemberExpression(member), [Argument::StringLiteral(given)])
                if member.property.name == "resolve" =>
            {
                (member.object.get_identifier_reference().map_or("", |object| object.name.as_str()), Some(given))
            }
            _ => ("", None),
        };
        if let (Some(given), "require") = (given, name) {
            self.0.push(Asked { name: given.value.display().to_string(), is_import: false });
        }
        walk::walk_call_expression(self, call);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_what_is_more_than_types() {
        let source = "import './first';\nexport enum Size { Small, Large = 'large' }\nnamespace Shop { export const name: string = 'x'; }\n\
                      class Page { constructor(private readonly at: number) {} }";
        let code = untyped(source, Path::new("page.ts")).unwrap();
        for part in
            ["import \"./first\"", "Size[\"Large\"] = \"large\"", "Shop.name = \"x\"", "this.at = at", "sourceMappingURL=data:"]
        {
            assert!(code.contains(part), "{part} is missing in {code}");
        }
        for part in ["enum ", "namespace ", "private "] {
            assert!(!code.contains(part), "{part} is left in {code}");
        }
        assert!(untyped("enum {", Path::new("page.ts")).is_err());
    }
}
