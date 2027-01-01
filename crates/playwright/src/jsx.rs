//! Elements written as `<Button label="Save" />`. They stand for a call that answers plain data.

use oxc_ast::ast;
use oxc_ast_visit::{Visit, walk};
use oxc_span::{GetSpan, Span};

use crate::for_node::Edits;

/// What a text between elements comes to: lines are joined, and what only indents them is dropped.
pub fn text(raw: &str) -> Option<String> {
    let last = raw.split('\n').count() - 1;
    let lines = raw.split('\n').enumerate().map(|(at, line)| {
        let line = if at == 0 { line } else { line.trim_start_matches(is_blank) };
        if at == last { line } else { line.trim_end_matches(is_blank) }
    });
    let lines: Vec<_> = lines.filter(|line| !line.is_empty()).collect();
    if lines.is_empty() { None } else { Some(decode(&lines.join(" "))) }
}

const fn is_blank(character: char) -> bool {
    matches!(character, ' ' | '\t' | '\r')
}

/// Replaces `&amp;` and the like.
pub fn decode(text: &str) -> String {
    let mut decoded = String::new();
    let mut rest = text;
    while let Some(start) = rest.find('&') {
        decoded.push_str(&rest[..start]);
        rest = &rest[start..];
        let entity = rest.find(';').and_then(|end| Some((entity(&rest[1..end])?, end)));
        let (character, end) = entity.unwrap_or(('&', 0));
        decoded.push(character);
        rest = &rest[end + 1..];
    }
    decoded + rest
}

fn entity(name: &str) -> Option<char> {
    if let Some(code) = name.strip_prefix('#') {
        let code = code.strip_prefix('x').map_or_else(|| code.parse(), |code| u32::from_str_radix(code, 16));
        return char::from_u32(code.ok()?);
    }
    Some(match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => '\u{a0}',
        "copy" => '©',
        "reg" => '®',
        "trade" => '™',
        "hellip" => '…',
        "ndash" => '–',
        "mdash" => '—',
        "lsquo" => '‘',
        "rsquo" => '’',
        "ldquo" => '“',
        "rdquo" => '”',
        "laquo" => '«',
        "raquo" => '»',
        "bull" => '•',
        "middot" => '·',
        "times" => '×',
        "larr" => '←',
        "rarr" => '→',
        "uarr" => '↑',
        "darr" => '↓',
        _ => return None,
    })
}

impl Edits<'_> {
    /// `{value}` becomes `(value)`.
    fn unwrap(&mut self, container: &ast::JSXExpressionContainer, end: &str) {
        self.edit(container.span.start, container.span.start + 1, "(");
        walk::walk_jsx_expression_container(self, container);
        self.edit(container.span.end - 1, container.span.end, format!("){end}"));
    }

    fn attribute(&mut self, attribute: &ast::JSXAttribute) {
        let name = attribute.name.span();
        self.replace(name, &quoted(&self.source[name.start as usize..name.end as usize]));
        let Some(value) = &attribute.value else { return self.edit(name.end, name.end, ": true,") };
        self.edit(name.end, value.span().start, ": ");
        match value {
            ast::JSXAttributeValue::StringLiteral(value) => {
                self.replace(value.span, &format!("{},", quoted(&decode(&value.value.display().to_string()))));
            }
            ast::JSXAttributeValue::ExpressionContainer(container) => self.unwrap(container, ","),
            other => {
                walk::walk_jsx_attribute_value(self, other);
                self.edit(other.span().end, other.span().end, ",");
            }
        }
    }

    fn children(&mut self, children: &[ast::JSXChild]) {
        let is_list = are_several(children);
        if let (true, Some(first)) = (children.iter().any(is_something), children.first()) {
            let start = first.span().start;
            self.edit(start, start, if is_list { " children: [" } else { " children: " });
        }
        for child in children {
            match child {
                ast::JSXChild::Text(part) => {
                    let text = text(&part.value).map(|text| format!("{},", quoted(&text)));
                    self.replace(part.span, &text.unwrap_or_default());
                }
                ast::JSXChild::ExpressionContainer(container) if is_something(child) => self.unwrap(container, ","),
                ast::JSXChild::ExpressionContainer(container) => self.replace(container.span, ""),
                ast::JSXChild::Spread(spread) => {
                    self.edit(spread.span.start, spread.expression.span().start, "...(");
                    self.visit_expression(&spread.expression);
                    self.edit(spread.expression.span().end, spread.span.end, "),");
                }
                other => {
                    walk::walk_jsx_child(self, other);
                    self.edit(other.span().end, other.span().end, ",");
                }
            }
        }
        if let (true, Some(last)) = (is_list, children.last()) {
            self.edit(last.span().end, last.span().end, "]");
        }
    }
}

fn are_several(children: &[ast::JSXChild]) -> bool {
    let is_spread = |child: &ast::JSXChild| matches!(child, ast::JSXChild::Spread(_));
    children.iter().filter(|child| is_something(child)).count() > 1 || children.iter().any(is_spread)
}

/// The function that makes an element with these children.
fn maker(children: &[ast::JSXChild]) -> &'static str {
    if are_several(children) { "_jsxs" } else { "_jsx" }
}

/// Whether a child is there at all, other than a comment or the space between lines.
pub fn is_something(child: &ast::JSXChild) -> bool {
    match child {
        ast::JSXChild::Text(part) => text(&part.value).is_some(),
        ast::JSXChild::ExpressionContainer(container) => !matches!(container.expression, ast::JSXExpression::EmptyExpression(_)),
        _ => true,
    }
}

/// A text as JavaScript writes it.
pub fn quoted(text: &str) -> String {
    let mut quoted = String::from('"');
    for character in text.chars() {
        match character {
            '"' | '\\' => quoted.extend(['\\', character]),
            '\n' => quoted.push_str("\\n"),
            '\r' => quoted.push_str("\\r"),
            other => quoted.push(other),
        }
    }
    quoted + "\""
}

impl Edits<'_> {
    pub fn element(&mut self, element: &ast::JSXElement) {
        let opening = &element.opening_element;
        self.visit_jsx_element_name(&opening.name);
        let name = opening.name.span();
        self.edit(opening.span.start, name.start, format!("{}(", maker(&element.children)));
        if let ast::JSXElementName::Identifier(_) | ast::JSXElementName::NamespacedName(_) = &opening.name {
            self.replace(name, &quoted(&self.source[name.start as usize..name.end as usize]));
        }
        let mut before = name.end;
        if let Some(types) = &opening.type_arguments {
            self.replace(types.span, "");
            before = types.span.end;
        }
        self.edit(before, before, ", {");
        for item in &opening.attributes {
            match item {
                ast::JSXAttributeItem::Attribute(attribute) => self.attribute(attribute),
                ast::JSXAttributeItem::SpreadAttribute(spread) => {
                    self.edit(spread.span.start, spread.argument.span().start, "...(");
                    self.visit_expression(&spread.argument);
                    self.edit(spread.argument.span().end, spread.span.end, "),");
                }
            }
        }
        match &element.closing_element {
            Some(closing) => {
                self.edit(opening.span.end - 1, opening.span.end, "");
                self.children(&element.children);
                self.replace(closing.span, "})");
            }
            None => {
                let text = &self.source[opening.span.start as usize..opening.span.end as usize];
                let slash =
                    opening.span.end - u32::try_from(text.len() - text.rfind('/').unwrap_or_default()).unwrap_or_default();
                self.replace(Span::new(slash, opening.span.end), "})");
            }
        }
    }

    pub fn fragment(&mut self, fragment: &ast::JSXFragment) {
        self.replace(fragment.opening_fragment.span, &format!("{}(_Fragment, {{", maker(&fragment.children)));
        self.children(&fragment.children);
        self.replace(fragment.closing_fragment.span, "})");
    }
}
