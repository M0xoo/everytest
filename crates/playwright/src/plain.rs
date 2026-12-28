//! Turns TypeScript into JavaScript for a browser, by blanking out what only a type checker reads.

use oxc_allocator::Allocator;
use oxc_ast::ast;
use oxc_ast_visit::{Visit, walk};
use oxc_parser::Parser;
use oxc_span::{GetSpan, SourceType, Span};
use oxc_syntax::scope::ScopeFlags;

/// The function that `source` is, as JavaScript, or nothing if it needs more than losing its types.
pub fn function_for_page(source: &str) -> Option<String> {
    let allocator = Allocator::default();
    let function = Parser::new(&allocator, source, SourceType::ts()).parse_expression().ok()?;
    without_types(source, function.span(), |types| types.visit_expression(&function))
}

/// The function given as an argument.
pub fn javascript(source: &str, function: &ast::Argument) -> Option<String> {
    without_types(source, function.span(), |types| types.visit_argument(function))
}

fn without_types(source: &str, whole: Span, visit: impl FnOnce(&mut Types)) -> Option<String> {
    let mut types = Types { source, spans: Vec::new(), statements: Vec::new() };
    visit(&mut types);
    let mut text = source[whole.start as usize..whole.end as usize].to_owned();
    for (start, end) in types.spans {
        let (start, end) = ((start - whole.start) as usize, (end - whole.start) as usize);
        let blank: String = text[start..end].chars().map(|character| if character == '\n' { '\n' } else { ' ' }).collect();
        // Several bytes can become one space, so everything after it would move.
        let padding = " ".repeat(end - start - blank.len());
        text.replace_range(start..end, &(blank + &padding));
    }
    for start in types.statements {
        let start = (start - whole.start) as usize;
        text.replace_range(start..=start, ";");
    }
    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, &text, SourceType::script()).parse_expression();
    parsed.is_ok().then_some(text)
}

struct Types<'s> {
    source: &'s str,
    spans: Vec<(u32, u32)>,
    /// Where a whole statement went, which keeps its neighbours apart.
    statements: Vec<u32>,
}

/// Words before a member of a class that say nothing at run time.
const MODIFIERS: &[&str] = &["public", "private", "protected", "readonly", "override"];

impl Types<'_> {
    fn blank(&mut self, span: Span) {
        self.spans.push((span.start, span.end));
    }
    /// Everything of `outer` after `inner`.
    fn blank_after(&mut self, inner: Span, outer: Span) {
        self.spans.push((inner.end, outer.end));
    }
    fn blank_statement(&mut self, span: Span) {
        self.blank(span);
        self.statements.push(span.start);
    }
    /// The first `mark` after `start`, as in `name?: string`.
    fn blank_mark(&mut self, start: u32, mark: char) {
        if let Some(offset) = self.source[start as usize..].find(mark) {
            let at = start + u32::try_from(offset).unwrap_or_default();
            self.spans.push((at, at + 1));
        }
    }
    /// The modifiers of a member from `start` to its key.
    fn blank_modifiers(&mut self, start: u32, key: u32) {
        let mut at = start;
        for word in self.source[start as usize..key as usize].split_inclusive(char::is_whitespace) {
            let end = at + u32::try_from(word.len()).unwrap_or_default();
            if MODIFIERS.contains(&word.trim_end()) {
                self.spans.push((at, end));
            }
            at = end;
        }
    }
}

impl<'a> Visit<'a> for Types<'_> {
    fn visit_ts_type_annotation(&mut self, types: &ast::TSTypeAnnotation<'a>) {
        self.blank(types.span);
    }
    fn visit_ts_type_parameter_declaration(&mut self, types: &ast::TSTypeParameterDeclaration<'a>) {
        self.blank(types.span);
    }
    fn visit_ts_type_parameter_instantiation(&mut self, types: &ast::TSTypeParameterInstantiation<'a>) {
        self.blank(types.span);
    }
    fn visit_ts_as_expression(&mut self, expression: &ast::TSAsExpression<'a>) {
        self.blank_after(expression.expression.span(), expression.span);
        self.visit_expression(&expression.expression);
    }
    fn visit_ts_satisfies_expression(&mut self, expression: &ast::TSSatisfiesExpression<'a>) {
        self.blank_after(expression.expression.span(), expression.span);
        self.visit_expression(&expression.expression);
    }
    fn visit_ts_non_null_expression(&mut self, expression: &ast::TSNonNullExpression<'a>) {
        self.blank_after(expression.expression.span(), expression.span);
        self.visit_expression(&expression.expression);
    }
    fn visit_formal_parameter(&mut self, parameter: &ast::FormalParameter<'a>) {
        if parameter.optional {
            let end = parameter.type_annotation.as_ref().map_or(parameter.span.end, |types| types.span.start);
            self.spans.push((parameter.pattern.span().end, end));
        }
        walk::walk_formal_parameter(self, parameter);
    }
    fn visit_ts_type_assertion(&mut self, expression: &ast::TSTypeAssertion<'a>) {
        self.spans.push((expression.span.start, expression.expression.span().start));
        self.visit_expression(&expression.expression);
    }
    fn visit_ts_type_alias_declaration(&mut self, declaration: &ast::TSTypeAliasDeclaration<'a>) {
        self.blank_statement(declaration.span);
    }
    fn visit_ts_interface_declaration(&mut self, declaration: &ast::TSInterfaceDeclaration<'a>) {
        self.blank_statement(declaration.span);
    }
    fn visit_variable_declaration(&mut self, declaration: &ast::VariableDeclaration<'a>) {
        if declaration.declare {
            return self.blank_statement(declaration.span);
        }
        walk::walk_variable_declaration(self, declaration);
    }
    fn visit_variable_declarator(&mut self, declarator: &ast::VariableDeclarator<'a>) {
        if declarator.definite {
            self.blank_mark(declarator.id.span().end, '!');
        }
        walk::walk_variable_declarator(self, declarator);
    }
    fn visit_function(&mut self, function: &ast::Function<'a>, flags: ScopeFlags) {
        if function.body.is_none() || function.declare {
            return self.blank_statement(function.span);
        }
        walk::walk_function(self, function, flags);
    }
    fn visit_ts_this_parameter(&mut self, this: &ast::TSThisParameter<'a>) {
        self.blank(this.span);
        let rest = self.source[this.span.end as usize..].trim_start();
        if rest.starts_with(',') {
            self.blank_mark(this.span.end, ',');
        }
    }
    fn visit_class(&mut self, class: &ast::Class<'a>) {
        if class.declare {
            return self.blank_statement(class.span);
        }
        if let (Some(first), Some(last)) = (class.implements.first(), class.implements.last()) {
            let before = &self.source[class.span.start as usize..first.span.start as usize];
            if let Some(offset) = before.rfind("implements") {
                self.spans.push((class.span.start + u32::try_from(offset).unwrap_or_default(), last.span.end));
            }
        }
        walk::walk_class(self, class);
    }
    fn visit_method_definition(&mut self, method: &ast::MethodDefinition<'a>) {
        if method.value.body.is_none() {
            return self.blank_statement(method.span);
        }
        let key = method.key.span();
        self.blank_modifiers(method.span.start, key.start);
        if method.optional {
            self.blank_mark(key.end, '?');
        }
        walk::walk_method_definition(self, method);
    }
    fn visit_property_definition(&mut self, property: &ast::PropertyDefinition<'a>) {
        if property.declare {
            return self.blank_statement(property.span);
        }
        let key = property.key.span();
        self.blank_modifiers(property.span.start, key.start);
        if property.optional || property.definite {
            self.blank_mark(key.end, if property.optional { '?' } else { '!' });
        }
        walk::walk_property_definition(self, property);
    }
    fn visit_ts_index_signature(&mut self, signature: &ast::TSIndexSignature<'a>) {
        self.blank_statement(signature.span);
    }
}
