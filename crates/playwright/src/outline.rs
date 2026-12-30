//! What a test file checks and does, for programs that compare two versions of it.

use oxc_allocator::Allocator;
use oxc_ast::ast;
use oxc_ast_visit::{Visit, walk};
use oxc_parser::Parser;
use oxc_span::{GetSpan, SourceType, Span};
use oxc_syntax::scope::ScopeFlags;

use crate::{SyntaxError, translate::Lines};

/// A test, a hook, a function, or what is outside of all of them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Unit {
    /// The groups around it, and its own name last. Empty for what is outside.
    pub name: Vec<String>,
    pub is_test: bool,
    pub line: u32,
    pub steps: Vec<Step>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    pub line: u32,
    pub kind: Kind,
    /// What it is inside of, from the outside in.
    pub within: Vec<Within>,
    /// The whole statement in bytes, if it is one of its own that can be left out.
    pub statement: Option<(usize, usize)>,
    /// It is a statement that nothing waits for, so that how it ends can go unheard.
    pub is_loose: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    Check(Check),
    Call(Call),
    /// Gives a value a name, also as a member of something. An answer is called `return`, a condition `if`.
    Named {
        name: String,
        value: String,
    },
    /// Ends the test before what comes after it.
    Leaves,
    Import {
        from: String,
        names: Vec<String>,
    },
}

/// `expect(subject).not.matcher(expected, options)`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Check {
    pub subject: String,
    pub is_not: bool,
    pub matcher: String,
    pub expected: Vec<String>,
    pub options: Vec<(String, String)>,
}

/// `on.method(arguments, options)`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Call {
    pub on: String,
    pub method: String,
    pub arguments: Vec<String>,
    pub options: Vec<(String, String)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Within {
    Condition,
    Loop,
    /// Its errors go nowhere.
    Swallowed,
}

/// The units of the file called `path`, in their order.
pub fn outline(source: &str, path: &std::path::Path) -> Result<Vec<Unit>, SyntaxError> {
    let kind = SourceType::from_path(path).unwrap_or_else(|_| SourceType::ts());
    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, source, kind).parse();
    let lines = Lines::new(source, &[]);
    if let Some(problem) = parsed.diagnostics.iter().next() {
        let offset = problem.labels.first().map_or(0, |label| label.offset() as usize);
        return Err(SyntaxError { at: lines.position(offset), message: problem.message.to_string() });
    }
    let mut outliner = Outliner {
        source,
        lines,
        units: vec![Unit { line: 1, ..Unit::default() }],
        open: vec![0],
        groups: Vec::new(),
        within: Vec::new(),
        statement: None,
        is_loose: false,
        named: None,
        deep: 0,
    };
    outliner.visit_program(&parsed.program);
    Ok(outliner.units)
}

struct Outliner<'s> {
    source: &'s str,
    lines: Lines<'s>,
    units: Vec<Unit>,
    /// Places of the units around this point.
    open: Vec<usize>,
    groups: Vec<String>,
    within: Vec<Within>,
    /// The statement that is only the expression being visited.
    statement: Option<Span>,
    /// Whether that statement waits for nothing.
    is_loose: bool,
    /// What the next function is called.
    named: Option<String>,
    /// How many functions without a name are around this point in its unit. That of a test is one.
    deep: usize,
}

const HOOKS: &[&str] = &["beforeEach", "afterEach", "beforeAll", "afterAll"];
/// Say how a test is to be taken, with or without one.
const MODIFIERS: &[&str] = &["skip", "fixme", "fail", "only", "slow"];
/// What these are given last is what they expect, also if it is an object.
const EXPECT_OBJECTS: &[&str] =
    &["toBe", "toEqual", "toStrictEqual", "toMatchObject", "toContainEqual", "toHaveProperty", "toHaveBeenCalledWith"];

impl<'s> Outliner<'s> {
    fn line(&self, span: Span) -> u32 {
        self.lines.position(span.start as usize).line
    }

    /// The code there, written in one way whatever its spaces, quotes and last commas were.
    fn text(&self, span: Span) -> String {
        plain(&self.source[span.start as usize..span.end as usize])
    }

    fn add(&mut self, at: Span, kind: Kind, statement: Option<Span>) {
        let step = Step {
            line: self.line(at),
            kind,
            within: self.within.clone(),
            statement: statement.map(|span| (span.start as usize, span.end as usize)),
            is_loose: statement.is_some() && self.is_loose,
        };
        let unit = self.open.last().copied().unwrap_or_default();
        self.units[unit].steps.push(step);
    }

    fn inside(&mut self, what: Within, visit: impl FnOnce(&mut Self)) {
        self.within.push(what);
        visit(self);
        self.within.pop();
    }

    fn name_value(&mut self, name: String, value: Span) {
        self.add(value, Kind::Named { name, value: self.text(value) }, None);
    }

    fn deeper(&mut self, visit: impl FnOnce(&mut Self)) {
        self.deep += 1;
        visit(self);
        self.deep -= 1;
    }

    /// Visits a function that is a unit of its own.
    fn unit(&mut self, name: String, is_test: bool, at: Span, visit: impl FnOnce(&mut Self)) {
        let mut path = self.groups.clone();
        path.push(name);
        self.units.push(Unit { name: path, is_test, line: self.line(at), steps: Vec::new() });
        self.open.push(self.units.len() - 1);
        let within = std::mem::take(&mut self.within);
        let deep = std::mem::replace(&mut self.deep, 0);
        visit(self);
        self.deep = deep;
        self.within = within;
        self.open.pop();
    }

    /// The options are the last argument, if it is an object.
    fn arguments(&self, arguments: &[ast::Argument], has_options: bool) -> (Vec<String>, Vec<(String, String)>) {
        let (plain, options) = match arguments.split_last() {
            Some((ast::Argument::ObjectExpression(options), rest)) if has_options => (rest, self.fields(options)),
            _ => (arguments, Vec::new()),
        };
        (plain.iter().map(|argument| self.text(argument.span())).collect(), options)
    }

    fn fields(&self, object: &ast::ObjectExpression) -> Vec<(String, String)> {
        let field = |property: &ast::ObjectPropertyKind| match property {
            ast::ObjectPropertyKind::ObjectProperty(property) => {
                let name = self.text(property.key.span()).trim_matches('\'').to_owned();
                (name, self.text(property.value.span()))
            }
            ast::ObjectPropertyKind::MethodProperty(method) => {
                (self.text(method.key.span()).trim_matches('\'').to_owned(), self.text(method.span))
            }
            ast::ObjectPropertyKind::SpreadProperty(spread) => ("...".to_owned(), self.text(spread.argument.span())),
        };
        object.properties.iter().map(field).collect()
    }

    /// `expect(…)` with what follows it, if `call` is the end of that.
    fn check(&self, call: &ast::CallExpression) -> Option<Check> {
        let ast::Expression::StaticMemberExpression(member) = call.callee.get_inner_expression() else { return None };
        let mut matcher = member.property.name.to_string();
        let has_options = !EXPECT_OBJECTS.contains(&matcher.as_str());
        let mut object = member.object.get_inner_expression();
        let mut is_not = false;
        loop {
            match object {
                ast::Expression::StaticMemberExpression(member) => {
                    match member.property.name.as_str() {
                        "not" => is_not = !is_not,
                        name => matcher = format!("{name}.{matcher}"),
                    }
                    object = member.object.get_inner_expression();
                }
                ast::Expression::CallExpression(expect) => {
                    let path = path_of(&expect.callee);
                    if path.first().is_none_or(|name| name != "expect") {
                        return None;
                    }
                    let subject = expect.arguments.first().map(|subject| self.text(subject.span())).unwrap_or_default();
                    let (expected, mut options) = self.arguments(&call.arguments, has_options);
                    if let Some(ast::Argument::ObjectExpression(given)) = expect.arguments.get(1) {
                        options.extend(self.fields(given));
                    }
                    return Some(Check { subject, is_not, matcher, expected, options });
                }
                _ => return None,
            }
        }
    }

    /// `test('…', …)` and its like. Answers whether it was one.
    fn declaration(&mut self, call: &ast::CallExpression) -> bool {
        let path = path_of(&call.callee);
        let Some((root, rest)) = path.split_first() else { return false };
        let is_known = matches!(root.as_str(), "test" | "it" | "describe" | "setup");
        let has = |name: &str| path.iter().any(|part| part == name);
        let last = rest.last().map_or(root.as_str(), String::as_str);
        let function = call
            .arguments
            .last()
            .filter(|last| matches!(last, ast::Argument::ArrowFunctionExpression(_) | ast::Argument::FunctionExpression(_)));
        let modifier = MODIFIERS.iter().find(|modifier| rest.iter().any(|part| part == *modifier));
        let (is_group, is_hook) = (has("describe"), HOOKS.contains(&last));
        let title = call.arguments.first().filter(|_| call.arguments.len() > 1 || function.is_none());
        let is_titled = matches!(
            title,
            Some(ast::Argument::StringLiteral(_) | ast::Argument::TemplateLiteral(_) | ast::Argument::BinaryExpression(_))
        );
        let marks_test = is_known && function.is_some() && (is_titled || is_group);
        if let Some(modifier) = modifier.filter(|_| is_known) {
            let arguments = call.arguments.iter().filter(|_| !marks_test);
            let arguments = arguments.map(|argument| self.text(argument.span())).collect();
            let how = Call { on: "test".to_owned(), method: (*modifier).to_owned(), arguments, options: Vec::new() };
            if !marks_test {
                self.add(call.span, Kind::Call(how), None);
                return true;
            }
            // It belongs to the test or group, which would else look the same.
            let name = title.filter(|_| is_titled).map(|title| self.name(title)).unwrap_or_default();
            if is_group {
                self.add(call.span, Kind::Call(Call { arguments: vec![name], ..how }), None);
            } else {
                self.unit(name, true, call.span, |this| {
                    this.add(call.span, Kind::Call(how), None);
                    this.details(call);
                });
                return true;
            }
        }
        let Some(function) = function else { return false };
        // Tests can have a function of their own to declare them. Inside of one there is no other.
        let is_outside = self.open.len() == 1;
        if !is_known && (!is_outside || !is_titled || !rest.is_empty()) || last == "step" || last == "extend" {
            return false;
        }
        if is_group {
            let name = title.filter(|_| is_titled).map(|title| self.name(title));
            let has_name = name.is_some();
            self.groups.extend(name);
            self.visit_argument(function);
            if has_name {
                self.groups.pop();
            }
        } else if is_hook {
            self.unit(last.to_owned(), false, call.span, |this| this.visit_argument(function));
        } else if is_titled && let Some(title) = title {
            let name = self.name(title);
            self.unit(name, true, call.span, |this| this.details(call));
        } else {
            return false;
        }
        true
    }

    /// What a test is given after its title.
    fn details(&mut self, call: &ast::CallExpression) {
        for argument in call.arguments.iter().skip(1) {
            if let ast::Argument::ObjectExpression(details) = argument {
                let how = Call {
                    on: "test".to_owned(),
                    method: "details".to_owned(),
                    arguments: Vec::new(),
                    options: self.fields(details),
                };
                self.add(call.span, Kind::Call(how), None);
            } else {
                self.visit_argument(argument);
            }
        }
    }

    fn name(&self, title: &ast::Argument) -> String {
        match title {
            ast::Argument::StringLiteral(title) => title.value.display().to_string(),
            title => self.text(title.span()),
        }
    }

    /// The function called `name`, as a unit.
    fn function(&mut self, name: String, at: Span, visit: impl FnOnce(&mut Self)) {
        self.unit(name, false, at, |this| {
            this.deep = 1;
            visit(this);
        });
    }
}

impl<'a> Visit<'a> for Outliner<'_> {
    fn visit_expression_statement(&mut self, statement: &ast::ExpressionStatement<'a>) {
        self.statement = Some(statement.span);
        self.is_loose = !matches!(statement.expression.get_inner_expression(), ast::Expression::AwaitExpression(_));
        walk::walk_expression_statement(self, statement);
        self.statement = None;
    }

    fn visit_call_expression(&mut self, call: &ast::CallExpression<'a>) {
        let statement = self.statement.take();
        if self.declaration(call) {
            return;
        }
        if let Some(check) = self.check(call) {
            self.add(call.span, Kind::Check(check), statement);
            // What it looks at can have checks and calls of its own.
            walk::walk_call_expression(self, call);
            return;
        }
        let (on, method) = match call.callee.get_inner_expression() {
            ast::Expression::StaticMemberExpression(member) => {
                (self.text(member.object.span()), member.property.name.to_string())
            }
            callee => (String::new(), self.text(callee.span())),
        };
        // It is the same test that they speak about.
        let on = if matches!(on.as_str(), "test.info()" | "testInfo") { "test".to_owned() } else { on };
        if on.is_empty() && method == "expect" {
            walk::walk_call_expression(self, call);
            return;
        }
        let (arguments, options) = self.arguments(&call.arguments, true);
        let is_catch = method == "catch";
        self.add(call.span, Kind::Call(Call { on, method, arguments, options }), statement);
        if is_catch {
            self.inside(Within::Swallowed, |this| this.visit_expression(&call.callee));
            self.visit_arguments(&call.arguments);
        } else {
            walk::walk_call_expression(self, call);
        }
    }

    fn visit_if_statement(&mut self, statement: &ast::IfStatement<'a>) {
        self.visit_expression(&statement.test);
        self.name_value("if".to_owned(), statement.test.span());
        self.inside(Within::Condition, |this| {
            this.visit_statement(&statement.consequent);
            statement.alternate.iter().for_each(|otherwise| this.visit_statement(otherwise));
        });
    }

    fn visit_switch_case(&mut self, case: &ast::SwitchCase<'a>) {
        self.inside(Within::Condition, |this| walk::walk_switch_case(this, case));
    }

    fn visit_conditional_expression(&mut self, expression: &ast::ConditionalExpression<'a>) {
        self.visit_expression(&expression.test);
        self.inside(Within::Condition, |this| {
            this.visit_expression(&expression.consequent);
            this.visit_expression(&expression.alternate);
        });
    }

    fn visit_logical_expression(&mut self, expression: &ast::LogicalExpression<'a>) {
        self.visit_expression(&expression.left);
        self.inside(Within::Condition, |this| this.visit_expression(&expression.right));
    }

    fn visit_try_statement(&mut self, statement: &ast::TryStatement<'a>) {
        let swallows = statement.handler.as_ref().is_some_and(|handler| {
            // One that ends in a throw hands on what went wrong.
            !matches!(handler.body.body.last(), Some(ast::Statement::ThrowStatement(_)))
        });
        if swallows {
            self.inside(Within::Swallowed, |this| this.visit_block_statement(&statement.block));
        } else {
            self.visit_block_statement(&statement.block);
        }
        if let Some(handler) = &statement.handler {
            self.inside(Within::Condition, |this| this.visit_block_statement(&handler.body));
        }
        if let Some(last) = &statement.finalizer {
            self.visit_block_statement(last);
        }
    }

    fn visit_for_statement(&mut self, statement: &ast::ForStatement<'a>) {
        self.inside(Within::Loop, |this| walk::walk_for_statement(this, statement));
    }

    fn visit_for_in_statement(&mut self, statement: &ast::ForInStatement<'a>) {
        self.inside(Within::Loop, |this| walk::walk_for_in_statement(this, statement));
    }

    fn visit_for_of_statement(&mut self, statement: &ast::ForOfStatement<'a>) {
        self.inside(Within::Loop, |this| walk::walk_for_of_statement(this, statement));
    }

    fn visit_while_statement(&mut self, statement: &ast::WhileStatement<'a>) {
        self.inside(Within::Loop, |this| walk::walk_while_statement(this, statement));
    }

    fn visit_return_statement(&mut self, statement: &ast::ReturnStatement<'a>) {
        walk::walk_return_statement(self, statement);
        // Others only end the function they are in, such as one that a list is sorted with.
        if self.deep <= 1 {
            if let Some(value) = &statement.argument {
                self.name_value("return".to_owned(), value.span());
            }
            self.add(statement.span, Kind::Leaves, None);
        }
    }

    fn visit_import_declaration(&mut self, import: &ast::ImportDeclaration<'a>) {
        let names = import.specifiers.iter().flatten().map(|name| name.local().name.to_string()).collect();
        self.add(import.span, Kind::Import { from: import.source.value.display().to_string(), names }, None);
    }

    fn visit_assignment_expression(&mut self, assignment: &ast::AssignmentExpression<'a>) {
        walk::walk_assignment_expression(self, assignment);
        let name = self.text(assignment.left.span());
        self.name_value(name, assignment.right.span());
    }

    fn visit_property_definition(&mut self, field: &ast::PropertyDefinition<'a>) {
        let name = self.text(field.key.span());
        let is_function = field.value.as_ref().is_some_and(|value| value.get_inner_expression().is_function());
        if is_function {
            self.named = Some(name);
        } else if let Some(value) = &field.value {
            self.name_value(format!("this.{name}"), value.span());
        }
        walk::walk_property_definition(self, field);
        self.named = None;
    }

    fn visit_variable_declarator(&mut self, declarator: &ast::VariableDeclarator<'a>) {
        if let ast::BindingPattern::BindingIdentifier(name) = &declarator.id
            && declarator.init.as_ref().is_some_and(|value| value.get_inner_expression().is_function())
        {
            self.named = Some(name.name.to_string());
        } else if let Some(value) = &declarator.init {
            let name = self.text(declarator.id.span());
            self.name_value(name, value.span());
        }
        walk::walk_variable_declarator(self, declarator);
        self.named = None;
    }

    fn visit_function(&mut self, function: &ast::Function<'a>, flags: ScopeFlags) {
        let name = self.named.take().or_else(|| function.id.as_ref().map(|name| name.name.to_string()));
        match name {
            Some(name) => self.function(name, function.span, |this| walk::walk_function(this, function, flags)),
            None => self.deeper(|this| walk::walk_function(this, function, flags)),
        }
    }

    fn visit_arrow_function_expression(&mut self, function: &ast::ArrowFunctionExpression<'a>) {
        match self.named.take() {
            Some(name) => {
                self.function(name, function.span, |this| walk::walk_arrow_function_expression(this, function));
            }
            None => self.deeper(|this| walk::walk_arrow_function_expression(this, function)),
        }
    }

    fn visit_class(&mut self, class: &ast::Class<'a>) {
        self.groups.push(class.id.as_ref().map(|name| name.name.to_string()).unwrap_or_default());
        walk::walk_class(self, class);
        self.groups.pop();
    }

    fn visit_method_definition(&mut self, method: &ast::MethodDefinition<'a>) {
        self.named = Some(self.text(method.key.span()));
        walk::walk_method_definition(self, method);
        self.named = None;
    }
}

/// `['test', 'describe', 'only']` of `test.describe.only`, and nothing of what is no such path.
fn path_of(callee: &ast::Expression) -> Vec<String> {
    match callee.get_inner_expression() {
        ast::Expression::Identifier(name) => vec![name.name.to_string()],
        ast::Expression::StaticMemberExpression(member) => {
            let mut path = path_of(&member.object);
            if !path.is_empty() {
                path.push(member.property.name.to_string());
            }
            path
        }
        _ => Vec::new(),
    }
}

/// `code` without comments, and with one way to write spaces, quotes and last commas.
fn plain(code: &str) -> String {
    let mut out = String::with_capacity(code.len());
    let mut rest = code.chars().peekable();
    let is_word = |letter: char| letter.is_alphanumeric() || letter == '_' || letter == '$';
    let mut had_space = false;
    while let Some(letter) = rest.next() {
        if letter.is_whitespace() {
            had_space = true;
            continue;
        }
        if letter == '/' && matches!(rest.peek(), Some('/')) {
            while rest.next_if(|letter| *letter != '\n').is_some() {}
            had_space = true;
            continue;
        }
        if letter == '/' && rest.next_if_eq(&'*').is_some() {
            let mut last = ' ';
            for letter in rest.by_ref() {
                if last == '*' && letter == '/' {
                    break;
                }
                last = letter;
            }
            had_space = true;
            continue;
        }
        if matches!(letter, ')' | ']' | '}') && out.ends_with(',') {
            out.pop();
        }
        if had_space && is_word(letter) && out.ends_with(is_word) {
            out.push(' ');
        }
        had_space = false;
        // A slash after a value divides; else it begins a pattern, in which spaces count too.
        let is_pattern = letter == '/' && !out.ends_with(|last: char| is_word(last) || matches!(last, ')' | ']'));
        if !matches!(letter, '\'' | '"' | '`') && !is_pattern {
            out.push(letter);
            continue;
        }
        let mut inside = String::new();
        let mut in_class = false;
        while let Some(next) = rest.next() {
            match next {
                '\\' => {
                    inside.push(next);
                    inside.extend(rest.next());
                    continue;
                }
                '[' if is_pattern => in_class = true,
                ']' if is_pattern => in_class = false,
                _ if next == letter && !in_class => break,
                _ => {}
            }
            inside.push(next);
        }
        let is_simple =
            letter != '/' && !inside.contains(['\'', '"', '`', '\\', '\n']) && !(letter == '`' && inside.contains("${"));
        let quote = if is_simple { '\'' } else { letter };
        out.push(quote);
        out.push_str(&inside);
        out.push(quote);
    }
    out
}
