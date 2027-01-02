//! Writes out what Node cannot read, with what it can: elements as calls, and decorators as calls when a class begins.
//! Also leaves out what is imported only as a type, which it could not tell.

use std::collections::HashSet;

use oxc_allocator::Allocator;
use oxc_ast::ast;
use oxc_ast_visit::{Visit, walk};
use oxc_parser::Parser;
use oxc_span::{GetSpan, SourceType, Span};

use crate::jsx::quoted;

/// Our loader knows what these lead to.
const ELEMENTS: &str = "import { jsx as _jsx, jsxs as _jsxs, Fragment as _Fragment } from \"everytest/jsx-runtime\"; ";
const DECORATORS: &str =
    "import { decorate as _decorate, decorated as _decorated, begin as _begin, field as _field } from \"everytest/decorators\"; ";

/// A file as Node can read it once its types are gone.
pub struct WrittenOut {
    /// Everything is still on its line.
    pub code: String,
    /// What it imports.
    pub imports: Vec<String>,
}

/// Stands before the packages that names are imported from, for `loader.mjs`.
const NAMES: &str = "/*names*/";

pub fn written_out(source: &str, kind: SourceType) -> Option<WrittenOut> {
    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, source, kind).parse();
    if !parsed.diagnostics.is_empty() {
        return None;
    }
    let mut edits = Edits {
        source,
        edits: Vec::new(),
        used: HashSet::new(),
        imports: Vec::new(),
        has_elements: false,
        has_decorators: false,
        is_beyond: false,
    };
    edits.visit_program(&parsed.program);
    if edits.is_beyond {
        return None;
    }
    if kind.is_typescript() {
        for statement in &parsed.program.body {
            if let ast::Statement::ImportDeclaration(import) = statement {
                edits.keep_used(import);
            }
        }
    }
    // Edits of the same place stay in the order they were made in.
    edits.edits.sort_by_key(|(span, _)| (span.start, span.end));
    let mut text = String::new();
    if edits.has_elements {
        text.push_str(ELEMENTS);
    }
    if edits.has_decorators {
        text.push_str(DECORATORS);
    }
    let mut done = 0;
    for (span, edit) in edits.edits {
        text.push_str(&source[done..span.start as usize]);
        text.push_str(&edit);
        done = span.end as usize;
    }
    text.push_str(&source[done..]);
    Some(WrittenOut { code: text, imports: edits.imports })
}

const fn kind_of(kind: ast::MethodDefinitionKind) -> &'static str {
    match kind {
        ast::MethodDefinitionKind::Get => "get",
        ast::MethodDefinitionKind::Set => "set",
        _ => "method",
    }
}

pub struct Edits<'s> {
    pub source: &'s str,
    edits: Vec<(Span, String)>,
    /// Names that stand for values somewhere.
    used: HashSet<String>,
    imports: Vec<String>,
    has_elements: bool,
    has_decorators: bool,
    /// Whether there is something this has no words for.
    is_beyond: bool,
}

impl<'s> Edits<'s> {
    pub fn edit(&mut self, start: u32, end: u32, text: impl Into<String>) {
        self.edits.push((Span::new(start, end), text.into()));
    }

    pub fn text(&self, span: Span) -> &'s str {
        &self.source[span.start as usize..span.end as usize]
    }

    /// Replaces a part, keeping the lines after it where they are.
    pub fn replace(&mut self, span: Span, text: &str) {
        let lines = self.text(span).matches('\n').count();
        self.edit(span.start, span.end, format!("{text}{}", "\n".repeat(lines)));
    }

    fn address(&self, source: &ast::StringLiteral) -> String {
        let text = self.text(source.span);
        text[1..text.len() - 1].to_owned()
    }

    /// Takes decorators out of the way, and answers them as a list.
    fn take(&mut self, decorators: &[ast::Decorator]) -> String {
        let mut list = String::from("[");
        for decorator in decorators {
            self.replace(decorator.span, "");
            // For the names in it. The text is taken as it is.
            let edits = self.edits.len();
            self.visit_expression(&decorator.expression);
            self.edits.truncate(edits);
            list.push_str(self.text(decorator.expression.span()));
            list.push(',');
        }
        // A line can end in a comment.
        list.replace('\n', " ") + "]"
    }

    /// Drops the names of an import that are only used as types.
    fn keep_used(&mut self, import: &ast::ImportDeclaration) {
        let Some(specifiers) = import.specifiers.as_ref().filter(|_| !import.import_kind.is_type()) else { return };
        let is_used = |item: &&ast::ImportDeclarationSpecifier| {
            let is_type = matches!(item, ast::ImportDeclarationSpecifier::ImportSpecifier(one) if one.import_kind.is_type());
            !is_type && self.used.contains(item.local().name.as_str())
        };
        let used: Vec<_> = specifiers.iter().filter(is_used).collect();
        let is_named =
            |item: &&&ast::ImportDeclarationSpecifier| matches!(item, ast::ImportDeclarationSpecifier::ImportSpecifier(_));
        let is_package = ![".", "/", "#", "node:"].iter().any(|start| import.source.value.starts_with(*start));
        let mark = if is_package && used.iter().any(|item| is_named(&item)) { NAMES } else { "" };
        if used.len() == specifiers.len() {
            return self.edit(import.source.span.start, import.source.span.start, mark);
        }
        if used.is_empty() {
            return self.replace(import.span, ";");
        }
        let (named, whole): (Vec<_>, Vec<_>) = used.into_iter().partition(|item| is_named(&item));
        let mut parts: Vec<_> = whole.iter().map(|item| self.text(item.span()).to_owned()).collect();
        if !named.is_empty() {
            let named: Vec<_> = named.iter().map(|item| self.text(item.span())).collect();
            parts.push(format!("{{ {} }}", named.join(", ")));
        }
        self.replace(Span::new(import.span.start, import.source.span.start), &format!("import {} from {mark}", parts.join(", ")));
    }

    /// Where the word `class` or `abstract` of a class begins, and where `class` ends.
    fn head(&self, class: &ast::Class) -> Option<(u32, u32)> {
        let from = class.decorators.iter().map(|decorator| decorator.span.end).max().unwrap_or_default().max(class.span.start);
        let head = self.text(Span::new(from, class.body.span.start));
        let word = head.find("class")?;
        let start = head[..word].find("abstract").unwrap_or(word);
        Some((from + u32::try_from(start).ok()?, from + u32::try_from(word).ok()? + 5))
    }

    /// Gives the parts of a class to their decorators as soon as there is a class. `name` is what the class calls itself.
    fn decorate_parts(&mut self, class: &ast::Class, name: &str) {
        let mut parts = String::new();
        let mut has_own = false;
        for part in &class.body.body {
            let (decorators, kind, key, is_static) = match part {
                ast::ClassElement::MethodDefinition(method) => {
                    (&method.decorators, kind_of(method.kind), &method.key, method.r#static)
                }
                ast::ClassElement::PropertyDefinition(field) => (&field.decorators, "field", &field.key, field.r#static),
                ast::ClassElement::AccessorProperty(_) => {
                    self.is_beyond = true;
                    continue;
                }
                _ => continue,
            };
            if decorators.is_empty() {
                continue;
            }
            let text = self.text(key.span());
            let key = match key {
                ast::PropertyKey::StaticIdentifier(_) => quoted(text),
                ast::PropertyKey::PrivateIdentifier(_) => {
                    self.is_beyond |= kind != "field";
                    quoted(text)
                }
                _ => text.to_owned(),
            };
            let list = self.take(decorators);
            parts.push_str(&format!("[\"{kind}\", {is_static}, {key}, {list}],"));
            has_own |= !is_static;
            if let ast::ClassElement::PropertyDefinition(field) = part {
                let owner = if is_static { "this".to_owned() } else { name.to_owned() };
                let call = format!("_field({owner}.#_made, {key}, this, ");
                match &field.value {
                    Some(value) => {
                        self.edit(value.span().start, value.span().start, call);
                        self.edit(value.span().end, value.span().end, ")");
                    }
                    None => {
                        let end = field.span.end - u32::from(self.text(field.span).ends_with(';'));
                        let semicolon = if self.source[end as usize..].starts_with(';') { "" } else { ";" };
                        self.edit(end, end, format!(" = {call}undefined){semicolon}"));
                    }
                }
            }
        }
        self.has_decorators = true;
        let list = self.take(&class.decorators);
        let begin = if has_own { format!(" #_begun = _begin({name}.#_made, this);") } else { String::new() };
        let start = class.body.span.start + 1;
        self.edit(start, start, format!(" static #_made = _decorate(this, [{parts}], {list}, {});{begin}", quoted(name)));
    }

    fn decorate(&mut self, class: &ast::Class, is_statement: bool) {
        let has_parts = class.body.body.iter().any(|part| match part {
            ast::ClassElement::MethodDefinition(method) => !method.decorators.is_empty(),
            ast::ClassElement::PropertyDefinition(field) => !field.decorators.is_empty(),
            ast::ClassElement::AccessorProperty(_) => true,
            _ => false,
        });
        if class.decorators.is_empty() && !has_parts {
            return;
        }
        let Some((start, end)) = self.head(class) else {
            self.is_beyond = true;
            return;
        };
        let name = class.id.as_ref().map_or("_Class", |id| id.name.as_str()).to_owned();
        if class.id.is_none() {
            self.edit(end, end, " _Class");
        }
        self.decorate_parts(class, &name);
        if class.decorators.is_empty() {
            return;
        }
        let before = if is_statement && class.id.is_some() { format!("let {name} = ") } else { String::new() };
        // Without `abstract`, which only a declaration may have.
        self.edit(start, end, format!("{before}_decorated(class"));
        self.edit(class.span.end, class.span.end, if is_statement { ");" } else { ")" });
    }
}

impl<'a> Visit<'a> for Edits<'_> {
    fn visit_jsx_element(&mut self, element: &ast::JSXElement<'a>) {
        self.has_elements = true;
        self.element(element);
    }

    fn visit_jsx_fragment(&mut self, fragment: &ast::JSXFragment<'a>) {
        self.has_elements = true;
        self.fragment(fragment);
    }

    fn visit_declaration(&mut self, declaration: &ast::Declaration<'a>) {
        if let ast::Declaration::ClassDeclaration(class) = declaration {
            self.decorate(class, true);
        }
        walk::walk_declaration(self, declaration);
    }

    fn visit_export_default_declaration(&mut self, export: &ast::ExportDefaultDeclaration<'a>) {
        if let ast::ExportDefaultDeclarationKind::ClassDeclaration(class) = &export.declaration {
            // Its name would be known to the file, too.
            self.is_beyond |= !class.decorators.is_empty() && class.id.is_some();
            self.decorate(class, false);
        }
        walk::walk_export_default_declaration(self, export);
    }

    fn visit_expression(&mut self, expression: &ast::Expression<'a>) {
        if let ast::Expression::ClassExpression(class) = expression {
            self.decorate(class, false);
        }
        walk::walk_expression(self, expression);
    }

    // Those of a class are given to it as they are written.
    fn visit_decorator(&mut self, _: &ast::Decorator<'a>) {}

    fn visit_identifier_reference(&mut self, name: &ast::IdentifierReference<'a>) {
        self.used.insert(name.name.to_string());
    }

    fn visit_import_declaration(&mut self, import: &ast::ImportDeclaration<'a>) {
        if !import.import_kind.is_type() {
            self.imports.push(self.address(&import.source));
        }
    }

    fn visit_export_all_declaration(&mut self, export: &ast::ExportAllDeclaration<'a>) {
        if !export.export_kind.is_type() {
            self.imports.push(self.address(&export.source));
        }
    }

    fn visit_export_from_declaration(&mut self, export: &ast::ExportFromDeclaration<'a>) {
        if !export.export_kind.is_type() {
            self.imports.push(self.address(&export.source));
        }
    }

    // Names in types are not used as values.
    fn visit_ts_type(&mut self, _: &ast::TSType<'a>) {}
    fn visit_ts_type_annotation(&mut self, _: &ast::TSTypeAnnotation<'a>) {}
    fn visit_ts_type_parameter_declaration(&mut self, _: &ast::TSTypeParameterDeclaration<'a>) {}
    fn visit_ts_type_parameter_instantiation(&mut self, _: &ast::TSTypeParameterInstantiation<'a>) {}
    fn visit_ts_class_implements(&mut self, _: &ast::TSClassImplements<'a>) {}
    fn visit_ts_type_alias_declaration(&mut self, _: &ast::TSTypeAliasDeclaration<'a>) {}
    fn visit_ts_interface_declaration(&mut self, _: &ast::TSInterfaceDeclaration<'a>) {}
}
