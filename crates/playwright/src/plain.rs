//! Turns TypeScript into JavaScript for a browser, by blanking out what only a type checker reads.

use oxc_allocator::Allocator;
use oxc_ast::ast;
use oxc_ast_visit::{Visit, walk};
use oxc_parser::Parser;
use oxc_span::{GetSpan, SourceType, Span};

/// The function given as an argument, or nothing if it needs more than losing its types.
pub fn javascript(source: &str, function: &ast::Argument) -> Option<String> {
    let mut types = Types::default();
    types.visit_argument(function);
    let whole = function.span();
    let mut text = source[whole.start as usize..whole.end as usize].to_owned();
    for (start, end) in types.0 {
        let (start, end) = ((start - whole.start) as usize, (end - whole.start) as usize);
        let blank: String = text[start..end].chars().map(|character| if character == '\n' { '\n' } else { ' ' }).collect();
        // Several bytes can become one space, so everything after it would move.
        let padding = " ".repeat(end - start - blank.len());
        text.replace_range(start..end, &(blank + &padding));
    }
    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, &text, SourceType::script()).parse_expression();
    parsed.is_ok().then_some(text)
}

#[derive(Default)]
struct Types(Vec<(u32, u32)>);

impl Types {
    fn blank(&mut self, span: Span) {
        self.0.push((span.start, span.end));
    }
    /// Everything of `outer` after `inner`.
    fn blank_after(&mut self, inner: Span, outer: Span) {
        self.0.push((inner.end, outer.end));
    }
}

impl<'a> Visit<'a> for Types {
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
            self.0.push((parameter.pattern.span().end, end));
        }
        walk::walk_formal_parameter(self, parameter);
    }
}
