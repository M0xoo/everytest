use std::{collections::HashSet, fmt::Display, sync::Arc};

use everytest_language::{
    Binary, Block, Catch, Class, Entry, Export, Expr, ExprKind, Field, Function, Import, Imported, Item, Logical, Method,
    MethodKind, Module, Name, Parameter, Pattern, Position, SYMBOL, Stmt, StmtKind, Unary,
};
use oxc_ast::ast;
use oxc_semantic::SemanticBuilder;
use oxc_span::{GetSpan, Span};
use oxc_syntax::operator::{AssignmentOperator, BinaryOperator, LogicalOperator, UnaryOperator, UpdateOperator};

use crate::{GLOBAL, OF_PROCESS, Obstacle, Translation, jsx, plain};

/// Where the lines of a text begin.
pub struct Lines<'s> {
    source: &'s str,
    starts: Vec<usize>,
    /// What each line stands for, if the text was made from another.
    origins: &'s [Position],
}

impl<'s> Lines<'s> {
    pub fn new(source: &'s str, origins: &'s [Position]) -> Self {
        let starts = std::iter::once(0).chain(source.match_indices('\n').map(|(at, _)| at + 1)).collect();
        Self { source, starts, origins }
    }

    pub fn position(&self, offset: usize) -> Position {
        let line = self.starts.partition_point(|start| *start <= offset);
        if let Some(origin) = self.origins.get(line - 1) {
            return *origin;
        }
        let column = self
            .source
            .get(self.starts[line - 1]..offset)
            .map_or(0, |before| if before.is_ascii() { before.len() } else { before.encode_utf16().count() });
        Position { line: number(line), column: number(column + 1) }
    }
}

fn number(value: usize) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}

pub fn program(program: &ast::Program, lines: Lines) -> Translation {
    let mut translator = Translator {
        imports: Vec::new(),
        lines,
        out: Translation::default(),
        used: HashSet::new(),
        is_for_page: false,
        variables: Vec::new(),
        referred: Vec::new(),
        fixed: HashSet::new(),
        assigned: HashSet::new(),
        private: 0,
    };
    let mut module = Module::default();
    module.body = translator.block(&program.body, &mut module.imports, &mut module.exports);
    translator.declare_variables(&[], &mut module.body);
    translator.keep_constants(program);
    // An import that is only used as a type is none at all.
    module.imports.append(&mut translator.imports);
    module.imports.retain(|import| translator.used.contains(&import.local));
    let named = program.body.iter().filter_map(|statement| match statement {
        ast::Statement::ImportDeclaration(import) => Some(translator.text(&import.source)),
        _ => None,
    });
    module.types = named.filter(|from| module.imports.iter().all(|import| import.from != *from)).collect();
    let exported =
        |name: &Name| module.exports.iter().any(|export| matches!(export, Export::Local { local, .. } if local == name));
    let mut out = translator.out;
    out.globals.retain(|(name, _)| !out.declared.contains(name) && !exported(name));
    out.methods.retain(|(name, _)| !name.starts_with(OF_PROCESS) || !out.declared.contains("process"));
    Translation { module, ..out }
}

struct Translator<'s> {
    /// Files imported in the middle of the code.
    imports: Vec<Import>,
    lines: Lines<'s>,
    out: Translation,
    /// Names something refers to as a value.
    used: HashSet<Name>,
    /// The same, one for each time.
    referred: Vec<Name>,
    /// Names something declares with `const` or `using`.
    fixed: HashSet<Name>,
    /// Names something assigns to.
    assigned: HashSet<Name>,
    /// How many classes with private members the code is in.
    private: usize,
    /// The function that is being translated uses something only a page has.
    is_for_page: bool,
    /// What the function that is being translated declares with `var`.
    variables: Vec<(Name, Position)>,
}

/// What a file still needed when a function in it began.
struct Before {
    variables: Vec<(Name, Position)>,
    is_for_page: bool,
    obstacles: usize,
    globals: usize,
    methods: usize,
}

fn bytes(span: Span) -> everytest_language::Span {
    everytest_language::Span { start: span.start as usize, end: span.end as usize }
}

const NOTHING: ExprKind = ExprKind::Undefined;

/// Methods that hand their function to the page.
const IN_PAGE_METHODS: &[&str] =
    &["evaluate", "evaluateAll", "evaluateHandle", "$eval", "$$eval", "waitForFunction", "addInitScript", "register"];

/// Global names that only pages have. A function that uses one is meant to be given to a page.
const OF_PAGES: &[&str] = &[
    "DOMParser",
    "HTMLElement",
    "HTMLInputElement",
    "MutationObserver",
    "document",
    "getComputedStyle",
    "getSelection",
    "localStorage",
    "location",
    "requestAnimationFrame",
    "sessionStorage",
    "window",
];

/// Methods of a promise, which a call must have become before they mean anything.
const PROMISE_METHODS: &[&str] = &["then", "catch", "finally"];

/// A name no test can have, for the part of a value that goes to `target`.
fn made_up(target: Expr, targets: &mut Vec<(Name, Expr)>) -> Pattern {
    let name = Name::from(format!("part {}", targets.len()));
    targets.push((Arc::clone(&name), target));
    Pattern::Name(name)
}

/// Gives variables that are there already what a declaration says.
fn assign(pattern: Pattern, at: Position, value: Expr) -> ExprKind {
    let variable = |name: Name| Expr { at, kind: ExprKind::Name(name) };
    let value = Box::new(value);
    if let Pattern::Name(name) = pattern {
        return ExprKind::Assign { target: Box::new(variable(name)), value };
    }
    let mut found = Vec::new();
    names(&pattern, &mut found);
    let targets = found.into_iter().map(|name| (Arc::clone(&name), variable(name))).collect();
    ExprKind::TakeApart { pattern, targets, value }
}

fn patterns<'a>(parameters: &'a [Parameter], rest: Option<&'a Pattern>) -> Vec<&'a Pattern> {
    parameters.iter().map(|parameter| &parameter.pattern).chain(rest).collect()
}

/// The names a pattern declares.
fn names(pattern: &Pattern, found: &mut Vec<Name>) {
    match pattern {
        Pattern::Name(name) => found.push(Arc::clone(name)),
        Pattern::Object { fields, rest } => {
            fields.iter().for_each(|(_, part)| names(&part.pattern, found));
            found.extend(rest.clone());
        }
        Pattern::List { items, rest } => {
            items.iter().flatten().for_each(|part| names(&part.pattern, found));
            rest.iter().for_each(|rest| names(rest, found));
        }
    }
}

/// `expect(call()).rejects` looks at how the call ends, so it must not end the test.
fn begin_expected(object: &mut Expr) {
    if let ExprKind::Call { arguments, .. } = &mut object.kind
        && let Some(Item::One(expected)) = arguments.first_mut()
        && let ExprKind::Call { .. } | ExprKind::Chain(_) = expected.kind
    {
        let begun = std::mem::replace(expected, Expr { at: expected.at, kind: NOTHING });
        *expected = Expr { at: begun.at, kind: ExprKind::Start(Box::new(begun)) };
    }
}

impl Translator<'_> {
    fn at(&self, span: Span) -> Position {
        self.lines.position(span.start as usize)
    }

    fn obstacle(&mut self, span: Span, what: impl Display) -> ExprKind {
        let at = self.at(span);
        self.out.obstacles.push(Obstacle { at, what: what.to_string() });
        NOTHING
    }

    fn declare(&mut self, name: &str) -> Name {
        let name = Name::from(name);
        self.out.declared.insert(Arc::clone(&name));
        name
    }

    fn refer(&mut self, name: &str, span: Span) -> Name {
        self.is_for_page |= OF_PAGES.contains(&name) && !self.out.declared.contains(name);
        let name = Name::from(name);
        self.referred.push(Arc::clone(&name));
        if self.used.insert(Arc::clone(&name)) {
            self.out.globals.push((Arc::clone(&name), self.at(span)));
        }
        name
    }

    /// Leaves it to Node to refuse a new value for a constant.
    fn keep_constants(&mut self, program: &ast::Program) {
        if self.fixed.is_disjoint(&self.assigned) {
            return;
        }
        // The names alone do not say whether it is the same variable.
        let known = SemanticBuilder::new().with_build_nodes(true).build(program).semantic;
        let scoping = known.scoping();
        for symbol in scoping.symbol_ids().filter(|symbol| scoping.symbol_flags(*symbol).is_const_variable()) {
            for reference in scoping.get_resolved_references(symbol).filter(|reference| reference.is_write()) {
                self.obstacle(known.reference_span(reference), "a new value for a constant");
            }
        }
    }

    // --- statements ---

    fn block(&mut self, body: &[ast::Statement], imports: &mut Vec<Import>, exports: &mut Vec<Export>) -> Block {
        let mut block = Block::with_capacity(body.len());
        for statement in body {
            self.module_statement(statement, imports, exports, &mut block);
        }
        block
    }

    fn inner_block(&mut self, body: &[ast::Statement]) -> Block {
        let mut block = Block::with_capacity(body.len());
        for (index, statement) in body.iter().enumerate() {
            self.statement(statement, &mut block);
            if let ast::Statement::VariableDeclaration(declaration) = statement
                && declaration.kind.is_using()
            {
                let rest = self.inner_block(&body[index + 1..]);
                block.push(self.using(declaration, rest));
                break;
            }
        }
        block
    }

    /// What follows `using x = …`, after which `x` is disposed of.
    fn using(&mut self, declaration: &ast::VariableDeclaration, rest: Block) -> Stmt {
        let at = self.at(declaration.span);
        let method = if declaration.kind.is_await_using() { "asyncDispose" } else { "dispose" };
        let dispose = declaration.declarations.iter().rev().filter_map(|variable| {
            let Pattern::Name(name) = self.pattern(&variable.id) else { return None };
            let expr = |kind| Expr { at, kind };
            let known = expr(ExprKind::Name(Arc::clone(&name)));
            let called = expr(call(member(at, expr(ExprKind::Name(name)), &format!("{SYMBOL}Symbol.{method}")), Vec::new()));
            let called = expr(ExprKind::Wait(Box::new(called)));
            let is_there = expr(ExprKind::Binary(Binary::LooselyNotEqual, Box::new(known), Box::new(expr(ExprKind::Null))));
            let then = vec![Stmt { at, kind: StmtKind::Expr(called) }];
            Some(Stmt { at, kind: StmtKind::If { condition: is_there, then, otherwise: Block::new() } })
        });
        Stmt { at, kind: StmtKind::Try { body: rest, catch: None, finally: dispose.collect() } }
    }

    /// The body of a loop or a branch, which may be a single statement.
    fn body(&mut self, statement: &ast::Statement) -> Block {
        match statement {
            ast::Statement::BlockStatement(block) => self.inner_block(&block.body),
            other => self.inner_block(std::slice::from_ref(other)),
        }
    }

    fn module_statement(
        &mut self,
        statement: &ast::Statement,
        imports: &mut Vec<Import>,
        exports: &mut Vec<Export>,
        out: &mut Block,
    ) {
        match statement {
            ast::Statement::ImportDeclaration(import) => {
                if import.import_kind.is_type() {
                    return;
                }
                let from = self.text(&import.source);
                for specifier in import.specifiers.iter().flatten() {
                    let (what, local) = match specifier {
                        ast::ImportDeclarationSpecifier::ImportSpecifier(one) if one.import_kind.is_type() => continue,
                        ast::ImportDeclarationSpecifier::ImportSpecifier(one) => {
                            (Imported::Name(one.imported.name().as_str().into()), &one.local)
                        }
                        ast::ImportDeclarationSpecifier::ImportDefaultSpecifier(one) => {
                            (Imported::Name("default".into()), &one.local)
                        }
                        ast::ImportDeclarationSpecifier::ImportNamespaceSpecifier(one) => (Imported::Everything, &one.local),
                    };
                    let local = self.declare(&local.name);
                    imports.push(Import { from: Arc::clone(&from), what, local });
                }
                if import.specifiers.is_none() {
                    // Only for what it does when it is loaded.
                    let local = Name::from(format!("import {from}"));
                    self.used.insert(Arc::clone(&local));
                    imports.push(Import { from, what: Imported::Everything, local });
                }
            }
            ast::Statement::ExportNamedDeclaration(export) => {
                if export.export_kind.is_type() {
                    return;
                }
                for specifier in &export.specifiers {
                    let local = self.refer(specifier.local.name().as_str(), specifier.span);
                    exports.push(Export::Local { local, exported: specifier.exported.name().as_str().into() });
                }
            }
            ast::Statement::ExportFromDeclaration(export) => {
                if export.export_kind.is_type() {
                    return;
                }
                let from = self.text(&export.source);
                exports.extend(export.specifiers.iter().map(|specifier| Export::From {
                    from: Arc::clone(&from),
                    what: Imported::Name(specifier.local.name().as_str().into()),
                    exported: specifier.exported.name().as_str().into(),
                }));
            }
            ast::Statement::ExportAllDeclaration(export) => {
                let from = self.text(&export.source);
                exports.push(match &export.exported {
                    Some(name) => Export::From { from, what: Imported::Everything, exported: name.name().as_str().into() },
                    None => Export::AllFrom(from),
                });
            }
            ast::Statement::ExportDeclaration(export) => {
                let before = out.len();
                self.declaration(&export.declaration, out);
                for statement in &out[before..] {
                    let mut names = Vec::new();
                    match &statement.kind {
                        StmtKind::Let { pattern, .. } => names_in(pattern, &mut names),
                        StmtKind::Function(function) => names.extend(function.name.clone()),
                        StmtKind::Class(class) => names.push(Arc::clone(&class.name)),
                        _ => {}
                    }
                    exports.extend(names.into_iter().map(|name| Export::Local { local: Arc::clone(&name), exported: name }));
                }
            }
            ast::Statement::ExportDefaultDeclaration(export) => {
                let at = self.at(export.span);
                let kind = match &export.declaration {
                    ast::ExportDefaultDeclarationKind::FunctionDeclaration(function) => {
                        if let Some(function) = self.function(function) {
                            StmtKind::Function(Arc::new(Function { name: function.name.or(Some("default".into())), ..function }))
                        } else {
                            return;
                        }
                    }
                    ast::ExportDefaultDeclarationKind::ClassDeclaration(class) => {
                        StmtKind::Class(Arc::new(self.class(class, "default")))
                    }
                    ast::ExportDefaultDeclarationKind::TSInterfaceDeclaration(_) => return,
                    other => {
                        let value = other.as_expression().map(|value| self.expression(value));
                        StmtKind::Let { pattern: Pattern::Name("default".into()), value }
                    }
                };
                let local = match &kind {
                    StmtKind::Function(function) => function.name.clone(),
                    StmtKind::Class(class) => Some(Arc::clone(&class.name)),
                    _ => None,
                };
                exports.push(Export::Local { local: local.unwrap_or_else(|| "default".into()), exported: "default".into() });
                out.push(Stmt { at, kind });
            }
            ast::Statement::TSExportAssignment(_) | ast::Statement::TSNamespaceExportDeclaration(_) => {
                self.obstacle(statement.span(), "`export =`");
            }
            other => self.statement(other, out),
        }
    }

    fn statement(&mut self, statement: &ast::Statement, out: &mut Block) {
        let at = self.at(statement.span());
        let kind = match statement {
            ast::Statement::ExpressionStatement(statement) => StmtKind::Expr(self.expression(&statement.expression)),
            ast::Statement::BlockStatement(block) => StmtKind::Block(self.inner_block(&block.body)),
            ast::Statement::BreakStatement(statement) => {
                StmtKind::Break(statement.label.as_ref().map(|label| label.name.as_str().into()))
            }
            ast::Statement::ContinueStatement(statement) => match &statement.label {
                Some(label) => StmtKind::Break(Some(next_turn(&label.name))),
                None => StmtKind::Continue,
            },
            ast::Statement::EmptyStatement(_) | ast::Statement::DebuggerStatement(_) => return,
            ast::Statement::IfStatement(statement) => StmtKind::If {
                condition: self.expression(&statement.test),
                then: self.body(&statement.consequent),
                otherwise: statement.alternate.as_ref().map(|other| self.body(other)).unwrap_or_default(),
            },
            ast::Statement::ReturnStatement(statement) => {
                StmtKind::Return(statement.argument.as_ref().map(|value| self.expression(value)))
            }
            ast::Statement::ThrowStatement(statement) => StmtKind::Throw(self.expression(&statement.argument)),
            ast::Statement::WhileStatement(statement) => StmtKind::Loop {
                condition: Some(self.expression(&statement.test)),
                after: None,
                body: self.body(&statement.body),
                counts: false,
            },
            ast::Statement::ForStatement(statement) => return self.counting_loop(statement, at, out),
            ast::Statement::ForOfStatement(statement) => {
                let (pattern, body) = self.turns(&statement.left, &statement.body);
                StmtKind::ForEach { pattern, list: self.expression(&statement.right), body }
            }
            ast::Statement::ForInStatement(statement) => {
                let (pattern, body) = self.turns(&statement.left, &statement.body);
                let object = Expr { at, kind: ExprKind::Name("Object".into()) };
                let keys = member(at, object, "keys");
                let list = Expr { at, kind: call(keys, vec![Item::One(self.expression(&statement.right))]) };
                StmtKind::ForEach { pattern, list, body }
            }
            ast::Statement::SwitchStatement(statement) => StmtKind::Switch {
                value: self.expression(&statement.discriminant),
                cases: statement
                    .cases
                    .iter()
                    .map(|case| (case.test.as_ref().map(|value| self.expression(value)), self.inner_block(&case.consequent)))
                    .collect(),
            },
            ast::Statement::TryStatement(statement) => StmtKind::Try {
                body: self.inner_block(&statement.block.body),
                catch: statement.handler.as_ref().map(|handler| Catch {
                    error: handler.param.as_ref().map(|param| self.pattern(&param.pattern)),
                    body: self.inner_block(&handler.body.body),
                }),
                finally: statement.finalizer.as_ref().map(|block| self.inner_block(&block.body)).unwrap_or_default(),
            },
            ast::Statement::DoWhileStatement(statement) => {
                // Its first round begins without asking.
                let is_first = Name::from(format!("first round at {}", statement.span.start));
                let expr = |kind| Box::new(Expr { at, kind });
                let value = Some(Expr { at, kind: ExprKind::Bool(true) });
                out.push(Stmt { at, kind: StmtKind::Let { pattern: Pattern::Name(Arc::clone(&is_first)), value } });
                let is_first = expr(ExprKind::Name(is_first));
                let condition = Box::new(self.expression(&statement.test));
                StmtKind::Loop {
                    condition: Some(Expr { at, kind: ExprKind::Logical(Logical::Or, is_first.clone(), condition) }),
                    after: Some(Expr { at, kind: ExprKind::Assign { target: is_first, value: expr(ExprKind::Bool(false)) } }),
                    body: self.body(&statement.body),
                    counts: false,
                }
            }
            ast::Statement::LabeledStatement(labeled) => {
                let mut body = self.body(&labeled.body);
                // Going on with the next turn of a loop is leaving this one.
                if let Some(body) = turn_of(&mut body) {
                    let label = next_turn(&labeled.label.name);
                    *body = vec![Stmt { at, kind: StmtKind::Labeled { label, body: std::mem::take(body) } }];
                }
                StmtKind::Labeled { label: labeled.label.name.as_str().into(), body }
            }
            other => match other.as_declaration() {
                Some(declaration) => return self.declaration(declaration, out),
                None => return drop(self.obstacle(statement.span(), "this statement")),
            },
        };
        out.push(Stmt { at, kind });
    }

    fn counting_loop(&mut self, statement: &ast::ForStatement, at: Position, out: &mut Block) {
        let mut block = Block::new();
        match &statement.init {
            Some(ast::ForStatementInit::VariableDeclaration(declaration)) => {
                if declaration.kind.is_using() {
                    self.obstacle(declaration.span, "`using` in the head of a loop");
                }
                self.variables(declaration, &mut block);
            }
            Some(other) => {
                let value = other.as_expression().map(|value| self.expression(value));
                block.extend(value.map(|value| Stmt { at, kind: StmtKind::Expr(value) }));
            }
            None => {}
        }
        let condition = statement.test.as_ref().map(|value| self.expression(value));
        let after = statement.update.as_ref().map(|value| self.expression(value));
        let counts = matches!(&statement.init, Some(ast::ForStatementInit::VariableDeclaration(declaration)) if declaration.kind.is_lexical());
        block.push(Stmt { at, kind: StmtKind::Loop { condition, after, body: self.body(&statement.body), counts } });
        out.push(Stmt { at, kind: StmtKind::Block(block) });
    }

    /// What a loop over a list declares for each turn, and what each turn does.
    fn turns(&mut self, left: &ast::ForStatementLeft, body: &ast::Statement) -> (Pattern, Block) {
        let at = self.at(left.span());
        let item = Name::from("item of this turn");
        let value = Expr { at, kind: ExprKind::Name(Arc::clone(&item)) };
        let kind = if let ast::ForStatementLeft::VariableDeclaration(declaration) = left {
            let pattern = self.pattern(&declaration.declarations[0].id);
            self.fix(declaration.kind, &pattern);
            if declaration.kind.is_using() {
                self.obstacle(declaration.span, "`using` in the head of a loop");
            }
            if !declaration.kind.is_var() {
                return (pattern, self.body(body));
            }
            self.keep_variables(&pattern, declaration.declarations[0].id.span());
            assign(pattern, at, value)
        } else {
            let mut targets = Vec::new();
            let pattern = self.target_pattern(left.to_assignment_target(), &mut targets);
            ExprKind::TakeApart { pattern, targets, value: Box::new(value) }
        };
        let body = StmtKind::Block(self.body(body));
        (Pattern::Name(item), vec![Stmt { at, kind: StmtKind::Expr(Expr { at, kind }) }, Stmt { at, kind: body }])
    }

    fn declaration(&mut self, declaration: &ast::Declaration, out: &mut Block) {
        let at = self.at(declaration.span());
        let kind = match declaration {
            ast::Declaration::VariableDeclaration(declaration) => return self.variables(declaration, out),
            ast::Declaration::FunctionDeclaration(function) => match self.function(function) {
                Some(function) => StmtKind::Function(Arc::new(function)),
                None => return,
            },
            ast::Declaration::ClassDeclaration(class) if class.declare => return,
            ast::Declaration::ClassDeclaration(class) => StmtKind::Class(Arc::new(self.class(class, "class"))),
            ast::Declaration::TSTypeAliasDeclaration(_)
            | ast::Declaration::TSInterfaceDeclaration(_)
            | ast::Declaration::TSGlobalDeclaration(_) => return,
            ast::Declaration::TSEnumDeclaration(declaration) => {
                if declaration.declare {
                    return;
                }
                let mut next = Some(0.0);
                let mut entries = Vec::new();
                for item in &declaration.body.members {
                    let at = self.at(item.span);
                    let key = Expr { at, kind: ExprKind::Text(item.id.static_name().display().to_string().into()) };
                    let value = match (&item.initializer, next) {
                        (Some(value), _) => self.expression(value),
                        (None, Some(value)) => Expr { at, kind: ExprKind::Number(value) },
                        (None, None) => Expr { at, kind: self.obstacle(item.span, "an enum member without a value") },
                    };
                    next = if let ExprKind::Number(value) = value.kind { Some(value + 1.0) } else { None };
                    if let ExprKind::Number(number) = value.kind {
                        // The number leads back to the name.
                        let number = Expr { at, kind: ExprKind::Text(number.to_string().into()) };
                        entries.push(Entry::Field { key: number, value: key.clone() });
                    }
                    entries.push(Entry::Field { key, value });
                }
                let value = Some(Expr { at, kind: ExprKind::Object(entries) });
                StmtKind::Let { pattern: Pattern::Name(self.declare(&declaration.id.name)), value }
            }
            other => return drop(self.obstacle(other.span(), "a namespace")),
        };
        out.push(Stmt { at, kind });
    }

    fn variables(&mut self, declaration: &ast::VariableDeclaration, out: &mut Block) {
        if declaration.declare {
            return;
        }
        for variable in &declaration.declarations {
            let at = self.at(variable.span);
            let pattern = self.pattern(&variable.id);
            self.fix(declaration.kind, &pattern);
            let value = variable.init.as_ref().map(|value| self.expression(value));
            if !declaration.kind.is_var() {
                out.push(Stmt { at, kind: StmtKind::Let { pattern, value } });
                continue;
            }
            self.keep_variables(&pattern, variable.id.span());
            out.extend(value.map(|value| Stmt { at, kind: StmtKind::Expr(Expr { at, kind: assign(pattern, at, value) }) }));
        }
    }

    fn fix(&mut self, kind: ast::VariableDeclarationKind, pattern: &Pattern) {
        if kind.is_const() || kind.is_using() {
            let mut found = Vec::new();
            names(pattern, &mut found);
            self.fixed.extend(found);
        }
    }

    fn keep_variables(&mut self, pattern: &Pattern, span: Span) {
        let at = self.at(span);
        // It would keep the parts, and not the variables.
        if ["=>", "function"].iter().any(|function| span.source_text(self.lines.source).contains(function)) {
            self.obstacle(span, "a function in what a `var` takes apart");
        }
        let mut found = Vec::new();
        names(pattern, &mut found);
        self.variables.extend(found.into_iter().map(|name| (name, at)));
    }

    // --- functions and classes ---

    fn begin_function(&mut self) -> Before {
        Before {
            variables: std::mem::take(&mut self.variables),
            is_for_page: std::mem::take(&mut self.is_for_page),
            obstacles: self.out.obstacles.len(),
            globals: self.out.globals.len(),
            methods: self.out.methods.len(),
        }
    }

    /// What a function for the page needs does not matter here, unless it is called here all the same.
    fn end_function(&mut self, before: Before, body: &mut Block) {
        if std::mem::replace(&mut self.is_for_page, before.is_for_page) {
            if let Some(obstacle) = self.out.obstacles.drain(before.obstacles..).next() {
                *body = vec![Stmt {
                    at: obstacle.at,
                    kind: StmtKind::Expr(Expr { at: obstacle.at, kind: ExprKind::Gap(obstacle.what.into()) }),
                }];
            }
            for (name, _) in self.out.globals.drain(before.globals..) {
                self.used.remove(&name);
            }
            self.out.methods.truncate(before.methods);
        }
        self.variables = before.variables;
    }

    /// A `var` is there in the whole function, whatever block its line is in.
    fn declare_variables(&mut self, parameters: &[&Pattern], body: &mut Block) {
        let mut known = Vec::new();
        for parameter in parameters {
            names(parameter, &mut known);
        }
        known.extend(body.iter().filter_map(|statement| match &statement.kind {
            StmtKind::Function(function) => function.name.clone(),
            _ => None,
        }));
        let mut start = Block::new();
        for (name, at) in std::mem::take(&mut self.variables) {
            if !known.contains(&name) {
                known.push(Arc::clone(&name));
                start.push(Stmt { at, kind: StmtKind::Let { pattern: Pattern::Name(name), value: None } });
            }
        }
        body.splice(0..0, start);
    }

    fn function(&mut self, function: &ast::Function) -> Option<Function> {
        // Only its types.
        let body = function.body.as_ref()?;
        let before = self.begin_function();
        let name = function.id.as_ref().map(|id| self.declare(&id.name));
        let (parameters, rest, assignments) = self.parameters(&function.params);
        let mut start = self.inner_block(&body.statements);
        // There is no `this` before `super()`, which may also set the same fields.
        let after = start.iter().position(is_super_call).map_or(0, |at| at + 1);
        start.splice(after..after, assignments);
        self.declare_variables(&patterns(&parameters, rest.as_ref()), &mut start);
        self.end_function(before, &mut start);
        Some(Function {
            name,
            parameters,
            rest,
            body: start,
            has_this: true,
            // Whoever goes through it waits for every value.
            is_async: function.r#async && !function.generator,
            is_generator: function.generator,
            span: bytes(function.span),
        })
    }

    fn arrow(&mut self, function: &ast::ArrowFunctionExpression) -> Function {
        let before = self.begin_function();
        let (parameters, rest, _) = self.parameters(&function.params);
        let mut body = match &function.body {
            ast::ArrowFunctionBody::FunctionBody(body) => self.inner_block(&body.statements),
            other => other
                .as_expression()
                .map(|value| {
                    let value = self.expression(value);
                    vec![Stmt { at: value.at, kind: StmtKind::Return(Some(value)) }]
                })
                .unwrap_or_default(),
        };
        self.declare_variables(&patterns(&parameters, rest.as_ref()), &mut body);
        self.end_function(before, &mut body);
        Function {
            name: None,
            parameters,
            rest,
            body,
            has_this: false,
            is_async: function.r#async,
            is_generator: false,
            span: bytes(function.span),
        }
    }

    /// Also answers the assignments that `constructor(private page: Page)` stands for.
    fn parameters(&mut self, parameters: &ast::FormalParameters) -> (Vec<Parameter>, Option<Pattern>, Block) {
        let mut assignments = Block::new();
        let items = parameters
            .items
            .iter()
            .enumerate()
            .map(|(at, item)| {
                let known = self.referred.len();
                let default = item.initializer.as_ref().map(|value| self.expression(value));
                let mut later = parameters.items[at..].iter().flat_map(|item| item.pattern.get_binding_identifiers());
                if later.any(|id| self.referred[known..].iter().any(|name| **name == *id.name)) {
                    self.obstacle(item.span, "a default that names a parameter which is not there yet");
                }
                let parameter = Parameter { pattern: self.pattern(&item.pattern), default };
                if (item.accessibility.is_some() || item.readonly)
                    && let Pattern::Name(name) = &parameter.pattern
                {
                    let at = self.at(item.span);
                    let target = member(at, Expr { at, kind: ExprKind::Name("this".into()) }, name);
                    let value = Expr { at, kind: ExprKind::Name(Arc::clone(name)) };
                    let assign = ExprKind::Assign { target: Box::new(target), value: Box::new(value) };
                    assignments.push(Stmt { at, kind: StmtKind::Expr(Expr { at, kind: assign }) });
                }
                parameter
            })
            .collect();
        let rest = parameters.rest.as_ref().map(|rest| self.pattern(&rest.rest.argument));
        (items, rest, assignments)
    }

    fn class(&mut self, class: &ast::Class, unnamed: &str) -> Class {
        let name = match &class.id {
            Some(id) => self.declare(&id.name),
            None => unnamed.into(),
        };
        let decorators = self.decorators(&class.decorators);
        let extends = class.heritage.as_ref().map(|heritage| self.expression(&heritage.expression));
        let mut translated = Class { name, decorators, extends, constructor: None, fields: Vec::new(), methods: Vec::new() };
        let is_private =
            class.body.body.iter().any(|element| element.property_key().is_some_and(ast::PropertyKey::is_private_identifier));
        if is_private && self.private > 0 {
            self.obstacle(class.span, "private members of a class in a class that has some");
        }
        self.private += usize::from(is_private);
        for element in &class.body.body {
            match element {
                ast::ClassElement::MethodDefinition(method) => {
                    let Some(name) = self.static_key(&method.key) else {
                        self.obstacle(method.span, "a method with a computed name");
                        continue;
                    };
                    let name = self.declare(&name);
                    let Some(function) = self.function(&method.value) else { continue };
                    if method.kind == ast::MethodDefinitionKind::Constructor
                        && class.heritage.is_some()
                        && !method.span.source_text(self.lines.source).contains("super(")
                    {
                        self.obstacle(method.span, "a constructor without super()");
                    }
                    let decorators = self.decorators(&method.decorators);
                    let function = Arc::new(Function { name: Some(Arc::clone(&name)), ..function });
                    match method.kind {
                        ast::MethodDefinitionKind::Constructor => translated.constructor = Some(function),
                        kind => {
                            let kind = match kind {
                                ast::MethodDefinitionKind::Get => MethodKind::Getter,
                                ast::MethodDefinitionKind::Set => MethodKind::Setter,
                                _ => MethodKind::Plain,
                            };
                            let is_static = method.r#static;
                            translated.methods.push(Method { name, decorators, function, kind, is_static });
                        }
                    }
                }
                ast::ClassElement::PropertyDefinition(field) => {
                    if field.declare {
                        continue;
                    }
                    let Some(name) = self.static_key(&field.key) else {
                        self.obstacle(field.span, "a field with a computed name");
                        continue;
                    };
                    let name = self.declare(&name);
                    let value = field.value.as_ref().map(|value| self.expression(value));
                    let decorators = self.decorators(&field.decorators);
                    translated.fields.push(Field { name, decorators, value, is_static: field.r#static });
                }
                ast::ClassElement::TSIndexSignature(_) => {}
                other => drop(self.obstacle(other.span(), "this part of a class")),
            }
        }
        self.private -= usize::from(is_private);
        translated
    }

    fn decorators(&mut self, decorators: &[ast::Decorator]) -> Vec<Expr> {
        decorators.iter().map(|decorator| self.expression(&decorator.expression)).collect()
    }

    fn pattern(&mut self, pattern: &ast::BindingPattern) -> Pattern {
        match pattern {
            ast::BindingPattern::BindingIdentifier(id) => Pattern::Name(self.declare(&id.name)),
            ast::BindingPattern::ObjectPattern(object) => {
                let mut fields = Vec::new();
                for property in &object.properties {
                    match self.static_key(&property.key) {
                        Some(key) => fields.push((key, self.parameter(&property.value))),
                        None => drop(self.obstacle(property.span, "taking a field with a computed name apart")),
                    }
                }
                let rest = object.rest.as_ref().and_then(|rest| match self.pattern(&rest.argument) {
                    Pattern::Name(name) => Some(name),
                    _ => None,
                });
                Pattern::Object { fields, rest }
            }
            ast::BindingPattern::ArrayPattern(list) => Pattern::List {
                items: list.elements.iter().map(|item| item.as_binding_pattern().map(|item| self.parameter(item))).collect(),
                rest: list.rest.as_ref().map(|rest| Box::new(self.pattern(&rest.argument))),
            },
            ast::BindingPattern::AssignmentPattern(assignment) => self.pattern(&assignment.left),
        }
    }

    fn parameter(&mut self, pattern: &ast::BindingPattern) -> Parameter {
        let default = match pattern {
            ast::BindingPattern::AssignmentPattern(assignment) => Some(self.expression(&assignment.right)),
            _ => None,
        };
        Parameter { pattern: self.pattern(pattern), default }
    }

    // --- expressions ---

    fn expression(&mut self, expression: &ast::Expression) -> Expr {
        let mut at = self.at(expression.span());
        let kind = match expression {
            ast::Expression::BooleanLiteral(value) => ExprKind::Bool(value.value),
            ast::Expression::NullLiteral(_) => ExprKind::Null,
            ast::Expression::NumericLiteral(value) => ExprKind::Number(value.value),
            ast::Expression::StringLiteral(value) => ExprKind::Text(self.text(value)),
            ast::Expression::RegExpLiteral(value) => {
                ExprKind::Regex { source: value.regex.pattern.text.as_str().into(), flags: value.regex.flags.to_string().into() }
            }
            ast::Expression::TemplateLiteral(template) => self.template(template),
            ast::Expression::TaggedTemplateExpression(tagged) => self.tagged(tagged),
            ast::Expression::Identifier(name) if name.name == "undefined" => ExprKind::Undefined,
            ast::Expression::Identifier(name) => ExprKind::Name(self.refer(&name.name, name.span)),
            ast::Expression::ThisExpression(_) => ExprKind::Name("this".into()),
            ast::Expression::Super(_) => ExprKind::Name("super".into()),
            ast::Expression::ArrayExpression(list) => ExprKind::List(
                list.elements
                    .iter()
                    .map(|item| match item {
                        ast::ArrayExpressionElement::SpreadElement(spread) => Item::Spread(self.expression(&spread.argument)),
                        ast::ArrayExpressionElement::Elision(gap) => {
                            Item::One(Expr { at, kind: self.obstacle(gap.span, "a list with an empty place") })
                        }
                        other => Item::One(self.expression(other.to_expression())),
                    })
                    .collect(),
            ),
            ast::Expression::ObjectExpression(object) => self.object(object),
            ast::Expression::ArrowFunctionExpression(function) => ExprKind::Function(Arc::new(self.arrow(function))),
            ast::Expression::FunctionExpression(function) => match self.function(function) {
                Some(function) => ExprKind::Function(Arc::new(function)),
                None => NOTHING,
            },
            ast::Expression::ClassExpression(class) => ExprKind::Class(Arc::new(self.class(class, ""))),
            ast::Expression::AwaitExpression(wait) => return self.wait(&wait.argument),
            ast::Expression::CallExpression(found) => {
                let called = self.call(found);
                at = called.at;
                // What waits for something is meant to overlap with what comes next.
                match &called.kind {
                    ExprKind::Call { callee, .. } if method_of(callee).is_some_and(|name| name.starts_with("waitFor")) => {
                        ExprKind::Start(Box::new(called))
                    }
                    _ => called.kind,
                }
            }
            ast::Expression::ChainExpression(chain) => {
                let inner = match &chain.expression {
                    ast::ChainElement::CallExpression(found) => self.call(found),
                    ast::ChainElement::TSNonNullExpression(inner) => self.expression(&inner.expression),
                    other => self.member(other.to_member_expression()),
                };
                at = inner.at;
                ExprKind::Chain(Box::new(inner))
            }
            ast::Expression::NewExpression(new) => {
                ExprKind::New { class: Box::new(self.expression(&new.callee)), arguments: self.arguments(&new.arguments) }
            }
            ast::Expression::UnaryExpression(unary) => match unary.operator {
                UnaryOperator::LogicalNot => ExprKind::Unary(Unary::Not, Box::new(self.expression(&unary.argument))),
                UnaryOperator::UnaryNegation => ExprKind::Unary(Unary::Negative, Box::new(self.expression(&unary.argument))),
                UnaryOperator::UnaryPlus => ExprKind::Unary(Unary::Number, Box::new(self.expression(&unary.argument))),
                UnaryOperator::Typeof => {
                    let is_for_page = self.is_for_page;
                    let value = self.expression(&unary.argument);
                    // Asking whether something is there works anywhere.
                    self.is_for_page = is_for_page;
                    ExprKind::Unary(Unary::TypeOf, Box::new(value))
                }
                UnaryOperator::Void => ExprKind::Unary(Unary::Nothing, Box::new(self.expression(&unary.argument))),
                UnaryOperator::BitwiseNot => ExprKind::Unary(Unary::Flip, Box::new(self.expression(&unary.argument))),
                UnaryOperator::Delete => match unary.argument.as_member_expression() {
                    Some(member) => ExprKind::Delete(Box::new(self.member(member))),
                    None => self.obstacle(unary.span, "deleting something that is no member"),
                },
            },
            ast::Expression::BinaryExpression(binary) => ExprKind::Binary(
                binary_operator(binary.operator),
                Box::new(self.expression(&binary.left)),
                Box::new(self.expression(&binary.right)),
            ),
            ast::Expression::LogicalExpression(logical) => {
                let operator = match logical.operator {
                    LogicalOperator::And => Logical::And,
                    LogicalOperator::Or => Logical::Or,
                    LogicalOperator::Coalesce => Logical::Default,
                };
                ExprKind::Logical(operator, Box::new(self.expression(&logical.left)), Box::new(self.expression(&logical.right)))
            }
            ast::Expression::BigIntLiteral(number) => ExprKind::BigInt(number.value.as_str().into()),
            ast::Expression::YieldExpression(given) => {
                let value = given.argument.as_ref().map_or(Expr { at, kind: NOTHING }, |value| self.expression(value));
                if given.delegate { ExprKind::YieldAll(Box::new(value)) } else { ExprKind::Yield(Box::new(value)) }
            }
            ast::Expression::ConditionalExpression(choice) => ExprKind::Conditional(Box::new([
                self.expression(&choice.test),
                self.expression(&choice.consequent),
                self.expression(&choice.alternate),
            ])),
            ast::Expression::AssignmentExpression(assignment) => self.assignment(assignment),
            ast::Expression::UpdateExpression(update) => {
                // Adding to a text would write behind it.
                let by = if update.operator == UpdateOperator::Increment { -1.0 } else { 1.0 };
                match self.target(&update.argument) {
                    Some(target) => ExprKind::Update {
                        target: Box::new(target),
                        operator: Binary::Subtract,
                        value: Box::new(Expr { at, kind: ExprKind::Number(by) }),
                        answers_old: !update.prefix,
                    },
                    None => NOTHING,
                }
            }
            ast::Expression::ImportExpression(import) => match &import.source {
                ast::Expression::StringLiteral(from) => {
                    // The files of a test are read before it runs, so this one is there already.
                    let from = self.text(from);
                    let local = Name::from(format!("import {from}"));
                    self.used.insert(Arc::clone(&local));
                    self.imports.push(Import { from, what: Imported::Everything, local: Arc::clone(&local) });
                    ExprKind::Name(local)
                }
                _ => self.obstacle(import.span, "importing a file whose name is computed"),
            },
            ast::Expression::ImportMeta(_) => ExprKind::Name("import.meta".into()),
            ast::Expression::JSXElement(element) => self.element(element),
            ast::Expression::JSXFragment(fragment) => self.fragment(fragment),
            ast::Expression::ParenthesizedExpression(inner) => return self.expression(&inner.expression),
            ast::Expression::TSAsExpression(inner) => return self.expression(&inner.expression),
            ast::Expression::TSSatisfiesExpression(inner) => return self.expression(&inner.expression),
            ast::Expression::TSTypeAssertion(inner) => return self.expression(&inner.expression),
            ast::Expression::TSNonNullExpression(inner) => return self.expression(&inner.expression),
            ast::Expression::TSInstantiationExpression(inner) => return self.expression(&inner.expression),
            other => match other.as_member_expression() {
                Some(found) => match self.global(found) {
                    Some(name) => ExprKind::Name(name),
                    None => return self.member(found),
                },
                None => self.obstacle(other.span(), "this expression"),
            },
        };
        Expr { at, kind }
    }

    /// An expression whose result is waited for, which is what calls do anyway.
    fn wait(&mut self, awaited: &ast::Expression) -> Expr {
        if let ast::Expression::ParenthesizedExpression(inner) = awaited {
            return self.wait(&inner.expression);
        }
        let ast::Expression::CallExpression(found) = awaited else {
            let value = self.expression(awaited);
            return Expr { at: value.at, kind: ExprKind::Wait(Box::new(value)) };
        };
        if found.callee.as_member_expression().is_some_and(|callee| callee.is_specific_member_access("Promise", "all")) {
            let at = self.at(found.span);
            let items = match found.arguments.first() {
                Some(ast::Argument::ArrayExpression(list)) => list
                    .elements
                    .iter()
                    .map(|item| match item {
                        ast::ArrayExpressionElement::SpreadElement(spread) => Item::Spread(self.expression(&spread.argument)),
                        ast::ArrayExpressionElement::Elision(gap) => {
                            Item::One(Expr { at, kind: self.obstacle(gap.span, "a list with an empty place") })
                        }
                        other => Item::One(self.wait(other.to_expression())),
                    })
                    .collect(),
                Some(other) => other.as_expression().map(|list| Item::Spread(self.expression(list))).into_iter().collect(),
                None => Vec::new(),
            };
            return Expr { at, kind: ExprKind::Together(items) };
        }
        let called = self.call(found);
        Expr { at: called.at, kind: ExprKind::Wait(Box::new(called)) }
    }

    /// The file that `require('…')` names, unless the file says itself what `require` is.
    fn required(&mut self, found: &ast::CallExpression) -> Option<Name> {
        let ast::Expression::Identifier(callee) = &found.callee else { return None };
        let [ast::Argument::StringLiteral(from)] = &found.arguments[..] else { return None };
        let is_own =
            ["const", "let", "var", "function"].iter().any(|word| self.lines.source.contains(&format!("{word} require")));
        (callee.name == "require" && !is_own).then(|| self.text(from))
    }

    fn call(&mut self, found: &ast::CallExpression) -> Expr {
        if let Some(from) = self.required(found) {
            // As with `import()`, the file is there already.
            let local = Name::from(format!("require {from}"));
            self.used.insert(Arc::clone(&local));
            self.imports.push(Import { from, what: Imported::Required, local: Arc::clone(&local) });
            return Expr { at: self.at(found.span), kind: ExprKind::Name(local) };
        }
        let mut callee = self.expression(&found.callee);
        let at = callee.at;
        let method = method_of(&callee).cloned();
        if let Some(method) = method {
            if let ExprKind::Member { object, .. } = &callee.kind
                && matches!(&object.kind, ExprKind::Name(name) if &**name == "process")
                && !(matches!(&*method, "on" | "once" | "off") && is_exit(found))
            {
                self.out.methods.push((format!("{OF_PROCESS}{method}").into(), at));
            }
            if PROMISE_METHODS.contains(&&*method)
                && let ExprKind::Member { object, .. } = &mut callee.kind
                && let ExprKind::Call { .. } | ExprKind::Chain(_) = object.kind
            {
                let begun = std::mem::replace(&mut **object, Expr { at, kind: NOTHING });
                **object = Expr { at, kind: ExprKind::Start(Box::new(begun)) };
            }
            if IN_PAGE_METHODS.contains(&&*method) {
                let arguments = found.arguments.iter().map(|argument| match argument {
                    ast::Argument::ArrowFunctionExpression(function) => Item::One(self.in_page(argument, function.span)),
                    ast::Argument::FunctionExpression(function) => Item::One(self.in_page(argument, function.span)),
                    ast::Argument::SpreadElement(spread) => Item::Spread(self.expression(&spread.argument)),
                    other => Item::One(self.expression(other.to_expression())),
                });
                let arguments = arguments.collect();
                self.out.methods.push((method, at));
                return Expr { at, kind: ExprKind::Call { callee: Box::new(callee), arguments, optional: found.optional } };
            }
            self.out.methods.push((method, at));
        }
        let arguments = self.arguments(&found.arguments);
        Expr { at, kind: ExprKind::Call { callee: Box::new(callee), arguments, optional: found.optional } }
    }

    fn in_page(&mut self, function: &ast::Argument, span: Span) -> Expr {
        let at = self.at(span);
        match plain::javascript(self.lines.source, function) {
            Some(source) => Expr { at, kind: ExprKind::InPage(source.into()) },
            None => Expr { at, kind: self.obstacle(span, "TypeScript in a function for the page") },
        }
    }

    fn arguments(&mut self, arguments: &[ast::Argument]) -> Vec<Item> {
        arguments
            .iter()
            .map(|argument| match argument {
                ast::Argument::SpreadElement(spread) => Item::Spread(self.expression(&spread.argument)),
                other => Item::One(self.expression(other.to_expression())),
            })
            .collect()
    }

    /// `globalThis.name` and `global.name`, which mean the same whatever the file itself calls `name`.
    fn global(&mut self, found: &ast::MemberExpression) -> Option<Name> {
        let ast::MemberExpression::StaticMemberExpression(found) = found else { return None };
        let ast::Expression::Identifier(object) = &found.object else { return None };
        let is_global = matches!(&*object.name, "globalThis" | "global") && !self.out.declared.contains(&*object.name);
        (is_global && !found.optional).then(|| self.refer(&format!("{GLOBAL}{}", found.property.name), found.span))
    }

    fn member(&mut self, found: &ast::MemberExpression) -> Expr {
        match found {
            ast::MemberExpression::StaticMemberExpression(found) => {
                let at = self.at(found.property.span);
                let mut object = self.expression(&found.object);
                if matches!(&*found.property.name, "rejects" | "resolves") {
                    begin_expected(&mut object);
                }
                let mut expr = member(at, object, &found.property.name);
                if let ExprKind::Member { optional, .. } = &mut expr.kind {
                    *optional = found.optional;
                }
                expr
            }
            ast::MemberExpression::ComputedMemberExpression(found) => {
                let object = Box::new(self.expression(&found.object));
                let key = Box::new(self.expression(&found.expression));
                let at = self.at(found.span);
                Expr { at, kind: ExprKind::Member { object, key, optional: found.optional } }
            }
            ast::MemberExpression::PrivateFieldExpression(found) => {
                let at = self.at(found.field.span);
                let object = self.expression(&found.object);
                member(at, object, &format!("#{}", found.field.name))
            }
        }
    }

    fn assignment(&mut self, assignment: &ast::AssignmentExpression) -> ExprKind {
        let Some(target) = assignment.left.as_simple_assignment_target() else {
            let mut targets = Vec::new();
            let pattern = self.target_pattern(&assignment.left, &mut targets);
            return ExprKind::TakeApart { pattern, targets, value: Box::new(self.expression(&assignment.right)) };
        };
        let Some(target) = self.target(target) else { return NOTHING };
        let value = self.expression(&assignment.right);
        let logical = |operator| {
            let value =
                Expr { at: value.at, kind: ExprKind::Logical(operator, Box::new(target.clone()), Box::new(value.clone())) };
            ExprKind::Assign { target: Box::new(target.clone()), value: Box::new(value) }
        };
        let operator = match assignment.operator {
            AssignmentOperator::Assign => return ExprKind::Assign { target: Box::new(target), value: Box::new(value) },
            AssignmentOperator::LogicalOr => return logical(Logical::Or),
            AssignmentOperator::LogicalAnd => return logical(Logical::And),
            AssignmentOperator::LogicalNullish => return logical(Logical::Default),
            other => other.to_binary_operator().map(binary_operator),
        };
        match operator {
            Some(operator) => ExprKind::Update { target: Box::new(target), operator, value: Box::new(value), answers_old: false },
            None => self.obstacle(assignment.span, format_args!("the operator `{}`", assignment.operator.as_str())),
        }
    }

    fn target(&mut self, target: &ast::SimpleAssignmentTarget) -> Option<Expr> {
        match target {
            ast::SimpleAssignmentTarget::AssignmentTargetIdentifier(name) => {
                let at = self.at(name.span);
                let name = self.refer(&name.name, name.span);
                self.assigned.insert(Arc::clone(&name));
                Some(Expr { at, kind: ExprKind::Name(name) })
            }
            other => match other.as_member_expression() {
                Some(found) => Some(self.member(found)),
                None => {
                    self.obstacle(other.span(), "assigning to this");
                    None
                }
            },
        }
    }

    /// The pattern of an assignment, with a made-up name for every variable or member it assigns to.
    fn target_pattern(&mut self, target: &ast::AssignmentTarget, targets: &mut Vec<(Name, Expr)>) -> Pattern {
        match target {
            ast::AssignmentTarget::ArrayAssignmentTarget(list) => Pattern::List {
                items: list
                    .elements
                    .iter()
                    .map(|item| Some(self.target_part(item.as_assignment_target_maybe_default()?, targets)))
                    .collect(),
                rest: list.rest.as_ref().map(|rest| Box::new(self.target_pattern(&rest.target, targets))),
            },
            ast::AssignmentTarget::ObjectAssignmentTarget(object) => {
                let mut fields = Vec::new();
                for property in &object.properties {
                    match property {
                        ast::AssignmentTargetProperty::AssignmentTargetPropertyIdentifier(field) => {
                            let name = self.refer(&field.binding.name, field.binding.span);
                            self.assigned.insert(Arc::clone(&name));
                            let expr = Expr { at: self.at(field.binding.span), kind: ExprKind::Name(Arc::clone(&name)) };
                            let default = field.init.as_ref().map(|default| self.expression(default));
                            fields.push((name, Parameter { pattern: made_up(expr, targets), default }));
                        }
                        ast::AssignmentTargetProperty::AssignmentTargetPropertyProperty(field) => {
                            match self.static_key(&field.name) {
                                Some(key) => fields.push((key, self.target_part(&field.binding, targets))),
                                None => drop(self.obstacle(field.span, "taking a field with a computed name apart")),
                            }
                        }
                    }
                }
                let rest = object.rest.as_ref().and_then(|rest| match self.target_pattern(&rest.target, targets) {
                    Pattern::Name(name) => Some(name),
                    _ => None,
                });
                Pattern::Object { fields, rest }
            }
            other => {
                let target = other.as_simple_assignment_target().and_then(|target| self.target(target));
                made_up(target.unwrap_or(Expr { at: self.at(other.span()), kind: NOTHING }), targets)
            }
        }
    }

    fn target_part(&mut self, part: &ast::AssignmentTargetMaybeDefault, targets: &mut Vec<(Name, Expr)>) -> Parameter {
        match part {
            ast::AssignmentTargetMaybeDefault::AssignmentTargetWithDefault(part) => {
                let default = Some(self.expression(&part.init));
                Parameter { pattern: self.target_pattern(&part.binding, targets), default }
            }
            other => match other.as_assignment_target() {
                Some(target) => Parameter { pattern: self.target_pattern(target, targets), default: None },
                None => Parameter { pattern: Pattern::List { items: Vec::new(), rest: None }, default: None },
            },
        }
    }

    fn object(&mut self, object: &ast::ObjectExpression) -> ExprKind {
        let mut entries = Vec::with_capacity(object.properties.len());
        let mut accessors = Vec::new();
        for property in &object.properties {
            entries.push(match property {
                ast::ObjectPropertyKind::SpreadProperty(spread) => Entry::Spread(self.expression(&spread.argument)),
                ast::ObjectPropertyKind::ObjectProperty(property) => {
                    let at = self.at(property.key.span());
                    let key = match self.static_key(&property.key) {
                        Some(name) => {
                            // A name with no function yet can still be the plan for one, as keys that become methods.
                            self.out.declared.insert(Arc::clone(&name));
                            Expr { at, kind: ExprKind::Text(name) }
                        }
                        None => match property.key.as_expression() {
                            Some(key) => self.expression(key),
                            None => continue,
                        },
                    };
                    Entry::Field { key, value: self.expression(&property.value) }
                }
                ast::ObjectPropertyKind::MethodProperty(method) => {
                    let at = self.at(method.key.span());
                    let name = self.static_key(&method.key);
                    if let Some(name) = &name {
                        self.out.declared.insert(Arc::clone(name));
                    }
                    let kind = match method.kind {
                        ast::ObjectMethodKind::Get => MethodKind::Getter,
                        ast::ObjectMethodKind::Set => MethodKind::Setter,
                        ast::ObjectMethodKind::Method => MethodKind::Plain,
                    };
                    if kind != MethodKind::Plain {
                        let Some(name) = name else {
                            self.obstacle(method.span, "a getter or a setter with a computed name");
                            continue;
                        };
                        let Some(function) = self.function(&method.value) else { continue };
                        let function = Arc::new(Function { name: Some(Arc::clone(&name)), ..function });
                        accessors.push(Method { name, decorators: Vec::new(), function, kind, is_static: false });
                        continue;
                    }
                    let key = match (name, method.key.as_expression()) {
                        (Some(name), _) => Expr { at, kind: ExprKind::Text(name) },
                        (None, Some(key)) => self.expression(key),
                        (None, None) => continue,
                    };
                    let Some(function) = self.function(&method.value) else { continue };
                    Entry::Field { key, value: Expr { at, kind: ExprKind::Function(Arc::new(function)) } }
                }
            });
        }
        if accessors.is_empty() {
            return ExprKind::Object(entries);
        }
        let accessors = Class {
            name: "Object".into(),
            decorators: Vec::new(),
            extends: None,
            constructor: None,
            fields: Vec::new(),
            methods: accessors,
        };
        ExprKind::ObjectWithAccessors { accessors: Arc::new(accessors), entries }
    }

    // --- elements ---

    /// Plain data with the type, the properties and the key, as Playwright has it.
    fn element(&mut self, element: &ast::JSXElement) -> ExprKind {
        let opening = &element.opening_element;
        let at = self.at(opening.name.span());
        let kind = match &opening.name {
            ast::JSXElementName::IdentifierReference(name) => ExprKind::Name(self.refer(&name.name, name.span)),
            ast::JSXElementName::MemberExpression(member) => self.element_member(member).kind,
            ast::JSXElementName::ThisExpression(_) => ExprKind::Name("this".into()),
            ast::JSXElementName::Identifier(name) => ExprKind::Text(name.name.as_str().into()),
            ast::JSXElementName::NamespacedName(name) => {
                ExprKind::Text(format!("{}:{}", name.namespace.name, name.name.name).into())
            }
        };
        let mut properties = Vec::new();
        let mut element_key = Expr { at, kind: NOTHING };
        for item in &opening.attributes {
            match item {
                ast::JSXAttributeItem::Attribute(attribute) => {
                    let at = self.at(attribute.span);
                    let value = match &attribute.value {
                        None => Expr { at, kind: ExprKind::Bool(true) },
                        Some(ast::JSXAttributeValue::StringLiteral(value)) => {
                            Expr { at, kind: ExprKind::Text(jsx::decode(&self.text(value)).into()) }
                        }
                        Some(ast::JSXAttributeValue::ExpressionContainer(container)) => container
                            .expression
                            .as_expression()
                            .map_or(Expr { at, kind: NOTHING }, |value| self.expression(value)),
                        Some(ast::JSXAttributeValue::Element(element)) => Expr { at, kind: self.element(element) },
                        Some(ast::JSXAttributeValue::Fragment(fragment)) => Expr { at, kind: self.fragment(fragment) },
                    };
                    let name = match &attribute.name {
                        ast::JSXAttributeName::Identifier(name) => Name::from(name.name.as_str()),
                        ast::JSXAttributeName::NamespacedName(name) => {
                            format!("{}:{}", name.namespace.name, name.name.name).into()
                        }
                    };
                    if &*name == "key" {
                        element_key = value;
                    } else {
                        properties.push(Entry::Field { key: Expr { at, kind: ExprKind::Text(name) }, value });
                    }
                }
                ast::JSXAttributeItem::SpreadAttribute(spread) => {
                    properties.push(Entry::Spread(self.expression(&spread.argument)));
                }
            }
        }
        self.children(at, &element.children, &mut properties);
        element_of(at, kind, properties, element_key)
    }

    fn fragment(&mut self, fragment: &ast::JSXFragment) -> ExprKind {
        let at = self.at(fragment.span);
        let mut properties = Vec::new();
        self.children(at, &fragment.children, &mut properties);
        let kind = ExprKind::Object(vec![field(at, "__pw_jsx_fragment", ExprKind::Bool(true))]);
        element_of(at, kind, properties, Expr { at, kind: NOTHING })
    }

    fn element_member(&mut self, member: &ast::JSXMemberExpression) -> Expr {
        let at = self.at(member.property.span);
        let object = match &member.object {
            ast::JSXMemberExpressionObject::IdentifierReference(name) => {
                Expr { at: self.at(name.span), kind: ExprKind::Name(self.refer(&name.name, name.span)) }
            }
            ast::JSXMemberExpressionObject::MemberExpression(inner) => self.element_member(inner),
            ast::JSXMemberExpressionObject::ThisExpression(_) => Expr { at, kind: ExprKind::Name("this".into()) },
        };
        let key = Box::new(Expr { at, kind: ExprKind::Text(member.property.name.as_str().into()) });
        Expr { at, kind: ExprKind::Member { object: Box::new(object), key, optional: false } }
    }

    fn children(&mut self, at: Position, children: &[ast::JSXChild], properties: &mut Vec<Entry>) {
        let mut items = Vec::new();
        for child in children.iter().filter(|child| jsx::is_something(child)) {
            let at = self.at(child.span());
            items.push(match child {
                ast::JSXChild::Text(part) => {
                    Item::One(Expr { at, kind: ExprKind::Text(jsx::text(&part.value).unwrap_or_default().into()) })
                }
                ast::JSXChild::Element(element) => Item::One(Expr { at, kind: self.element(element) }),
                ast::JSXChild::Fragment(fragment) => Item::One(Expr { at, kind: self.fragment(fragment) }),
                ast::JSXChild::ExpressionContainer(container) => match container.expression.as_expression() {
                    Some(value) => Item::One(self.expression(value)),
                    None => continue,
                },
                ast::JSXChild::Spread(spread) => Item::Spread(self.expression(&spread.expression)),
            });
        }
        let value = match items.pop() {
            None => return,
            Some(Item::One(only)) if items.is_empty() => only.kind,
            Some(last) => {
                items.push(last);
                ExprKind::List(items)
            }
        };
        properties.push(field(at, "children", value));
    }

    /// A function called with the texts of a template and the values between them.
    fn tagged(&mut self, tagged: &ast::TaggedTemplateExpression) -> ExprKind {
        let template = &tagged.quasi;
        if tagged.tag.as_member_expression().is_some_and(|tag| tag.is_specific_member_access("String", "raw")) {
            let texts = template.quasis.iter().map(|part| part.value.raw.as_str().into()).collect();
            return ExprKind::Template {
                texts,
                values: template.expressions.iter().map(|value| self.expression(value)).collect(),
            };
        }
        let at = self.at(template.span);
        let callee = Box::new(self.expression(&tagged.tag));
        let raw = template.quasis.iter().map(|part| part.value.raw.as_str().into()).collect();
        let texts = Item::One(Expr { at, kind: ExprKind::Texts { texts: self.texts_of(template), raw } });
        let values = template.expressions.iter().map(|value| Item::One(self.expression(value)));
        ExprKind::Call { callee, arguments: [texts].into_iter().chain(values).collect(), optional: false }
    }

    fn template(&mut self, template: &ast::TemplateLiteral) -> ExprKind {
        let texts = self.texts_of(template);
        ExprKind::Template { texts, values: template.expressions.iter().map(|value| self.expression(value)).collect() }
    }

    fn static_key(&mut self, key: &ast::PropertyKey) -> Option<Name> {
        match key {
            ast::PropertyKey::PrivateIdentifier(name) => Some(format!("#{}", name.name).into()),
            // `[Symbol.iterator]` and the like.
            ast::PropertyKey::StaticMemberExpression(member) if member.object.is_specific_id("Symbol") => {
                Some(format!("{SYMBOL}Symbol.{}", member.property.name).into())
            }
            other => other.static_name().map(|name| name.as_js_str().display().to_string().into()),
        }
    }

    fn text(&mut self, literal: &ast::StringLiteral) -> Name {
        if literal.value.has_lone_surrogate() {
            self.obstacle(literal.span, HALF);
        }
        literal.value.display().to_string().into()
    }

    fn texts_of(&mut self, template: &ast::TemplateLiteral) -> Vec<Name> {
        if template.quasis.iter().any(|part| part.value.cooked.is_some_and(|text| text.has_lone_surrogate())) {
            self.obstacle(template.span, HALF);
        }
        let text = |part: &ast::TemplateElement| {
            part.value.cooked.map_or_else(|| part.value.raw.as_str().into(), |text| Name::from(text.display().to_string()))
        };
        template.quasis.iter().map(text).collect()
    }
}

/// What texts cannot hold here.
const HALF: &str = "a text with half of a character";

/// What each turn of the loop does that `block` ends with. What a loop declares, and its other labels, are around it.
fn turn_of(block: &mut Block) -> Option<&mut Block> {
    match &mut block.last_mut()?.kind {
        StmtKind::Loop { body, .. } | StmtKind::ForEach { body, .. } => Some(body),
        StmtKind::Block(inner) | StmtKind::Labeled { body: inner, .. } => turn_of(inner),
        _ => None,
    }
}

/// The label of a single turn of a loop that has a label.
fn next_turn(label: &str) -> Name {
    format!("next turn of {label}").into()
}

fn is_super_call(statement: &Stmt) -> bool {
    matches!(&statement.kind, StmtKind::Expr(Expr { kind: ExprKind::Call { callee, .. }, .. })
        if matches!(&callee.kind, ExprKind::Name(name) if &**name == "super"))
}

fn member(at: Position, object: Expr, name: &str) -> Expr {
    let key = Expr { at, kind: ExprKind::Text(name.into()) };
    Expr { at, kind: ExprKind::Member { object: Box::new(object), key: Box::new(key), optional: false } }
}

fn call(callee: Expr, arguments: Vec<Item>) -> ExprKind {
    ExprKind::Call { callee: Box::new(callee), arguments, optional: false }
}

/// Whether it is about the end of a process, the one event of it that needs no Node.
fn is_exit(call: &ast::CallExpression) -> bool {
    matches!(call.arguments.first(), Some(ast::Argument::StringLiteral(event)) if event.value == "exit")
}

/// The name in `object.name`.
fn method_of(callee: &Expr) -> Option<&Name> {
    match &callee.kind {
        ExprKind::Member { key, .. } => match &key.kind {
            ExprKind::Text(name) => Some(name),
            _ => None,
        },
        _ => None,
    }
}

fn names_in(pattern: &Pattern, names: &mut Vec<Name>) {
    match pattern {
        Pattern::Name(name) => names.push(Arc::clone(name)),
        Pattern::Object { fields, rest } => {
            fields.iter().for_each(|(_, field)| names_in(&field.pattern, names));
            names.extend(rest.clone());
        }
        Pattern::List { items, rest } => {
            items.iter().flatten().for_each(|item| names_in(&item.pattern, names));
            rest.iter().for_each(|rest| names_in(rest, names));
        }
    }
}

fn binary_operator(operator: BinaryOperator) -> Binary {
    match operator {
        BinaryOperator::Addition => Binary::Add,
        BinaryOperator::Instanceof => Binary::InstanceOf,
        BinaryOperator::Subtraction => Binary::Subtract,
        BinaryOperator::Multiplication => Binary::Multiply,
        BinaryOperator::Division => Binary::Divide,
        BinaryOperator::Remainder => Binary::Remainder,
        BinaryOperator::Exponential => Binary::Power,
        BinaryOperator::StrictEquality => Binary::Equal,
        BinaryOperator::StrictInequality => Binary::NotEqual,
        BinaryOperator::Equality => Binary::LooselyEqual,
        BinaryOperator::Inequality => Binary::LooselyNotEqual,
        BinaryOperator::LessThan => Binary::Less,
        BinaryOperator::LessEqualThan => Binary::LessOrEqual,
        BinaryOperator::GreaterThan => Binary::Greater,
        BinaryOperator::GreaterEqualThan => Binary::GreaterOrEqual,
        BinaryOperator::In => Binary::In,
        BinaryOperator::BitwiseAnd => Binary::BitAnd,
        BinaryOperator::BitwiseOR => Binary::BitOr,
        BinaryOperator::BitwiseXOR => Binary::BitXor,
        BinaryOperator::ShiftLeft => Binary::ShiftLeft,
        BinaryOperator::ShiftRight => Binary::ShiftRight,
        BinaryOperator::ShiftRightZeroFill => Binary::ShiftRightUnsigned,
    }
}

fn field(at: Position, name: &str, value: ExprKind) -> Entry {
    Entry::Field { key: Expr { at, kind: ExprKind::Text(name.into()) }, value: Expr { at, kind: value } }
}

fn element_of(at: Position, kind: ExprKind, properties: Vec<Entry>, key: Expr) -> ExprKind {
    ExprKind::Object(vec![
        field(at, "__pw_type", ExprKind::Text("jsx".into())),
        field(at, "type", kind),
        field(at, "props", ExprKind::Object(properties)),
        field(at, "key", key.kind),
    ])
}
