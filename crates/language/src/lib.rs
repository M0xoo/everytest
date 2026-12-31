//! What a test file means to EveryTest, whatever it was written in.
//!
//! The language is small on purpose: values, functions and control flow. Everything about testing, such as `test`,
//! `expect` or `page`, is a value the engine provides. Every call finishes before the next one starts, so there is
//! nothing to await; work that has to overlap says so with [`ExprKind::Start`] and [`ExprKind::Together`].

use std::sync::Arc;

pub type Name = Arc<str>;

/// Begins the names of members that are known by a symbol. The rest is what the symbol is called.
pub const SYMBOL: char = '\0';

/// Where something is written. Two programs that differ only in this are equal.
#[derive(Debug, Clone, Copy, Default)]
pub struct Position {
    pub line: u32,
    pub column: u32,
}

impl PartialEq for Position {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Module {
    pub imports: Vec<Import>,
    /// The modules of which only types are used.
    pub types: Vec<Name>,
    pub body: Block,
    pub exports: Vec<Export>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Import {
    pub from: Name,
    pub what: Imported,
    pub local: Name,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Imported {
    Name(Name),
    Everything,
    /// What `require` answers.
    Required,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Export {
    Local {
        local: Name,
        exported: Name,
    },
    /// Handed on from another module.
    From {
        from: Name,
        what: Imported,
        exported: Name,
    },
    AllFrom(Name),
}

pub type Block = Vec<Stmt>;

#[derive(Debug, Clone, PartialEq)]
pub struct Stmt {
    pub at: Position,
    pub kind: StmtKind,
}

#[derive(Debug, Clone, PartialEq)]
pub enum StmtKind {
    Expr(Expr),
    Let {
        pattern: Pattern,
        value: Option<Expr>,
    },
    /// Known in its whole block, also before this line.
    Function(Arc<Function>),
    Class(Arc<Class>),
    If {
        condition: Expr,
        then: Block,
        otherwise: Block,
    },
    ForEach {
        pattern: Pattern,
        list: Expr,
        body: Block,
    },
    Loop {
        condition: Option<Expr>,
        after: Option<Expr>,
        body: Block,
        /// Every turn has the variables of the block around it to itself, as those of a `for (let …)`.
        counts: bool,
    },
    Block(Block),
    Return(Option<Expr>),
    /// Ends the loop around it, or whatever has this label.
    Break(Option<Name>),
    Continue,
    Labeled {
        label: Name,
        body: Block,
    },
    Throw(Expr),
    Try {
        body: Block,
        catch: Option<Catch>,
        finally: Block,
    },
    /// Runs from the case that fits, or the one without a value, until a break.
    Switch {
        value: Expr,
        cases: Vec<(Option<Expr>, Block)>,
    },
}

/// Its functions see the object they belong to as `this`, and what they replace in `super`.
#[derive(Debug, Clone, PartialEq)]
pub struct Class {
    pub name: Name,
    /// Functions that change the class, or say what is to happen with it.
    pub decorators: Vec<Expr>,
    pub extends: Option<Expr>,
    pub constructor: Option<Arc<Function>>,
    pub fields: Vec<Field>,
    pub methods: Vec<Method>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Field {
    pub name: Name,
    pub decorators: Vec<Expr>,
    pub value: Option<Expr>,
    pub is_static: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Method {
    pub name: Name,
    pub decorators: Vec<Expr>,
    pub function: Arc<Function>,
    pub kind: MethodKind,
    pub is_static: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MethodKind {
    Plain,
    /// Called by reading the member.
    Getter,
    /// Called by giving the member a value.
    Setter,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Catch {
    pub error: Option<Pattern>,
    pub body: Block,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Function {
    pub name: Option<Name>,
    pub parameters: Vec<Parameter>,
    /// Takes all remaining arguments as a list.
    pub rest: Option<Pattern>,
    pub body: Block,
    /// Whether `this` is the object it is called on, instead of what it is around the function.
    pub has_this: bool,
    /// Whether its result is a promise, for callers that do not wait.
    pub is_async: bool,
    /// Whether it only runs as far as somebody asks for what it yields.
    pub is_generator: bool,
    /// Where it is in the file, in bytes.
    pub span: Span,
}

/// A part of a file. Like a [`Position`], it makes no difference between two programs.
#[derive(Debug, Clone, Copy, Default, Eq)]
pub struct Span {
    pub start: usize,
    pub end: usize,
}

impl PartialEq for Span {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Parameter {
    pub pattern: Pattern,
    pub default: Option<Expr>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Pattern {
    Name(Name),
    Object { fields: Vec<(Name, Parameter)>, rest: Option<Name> },
    List { items: Vec<Option<Parameter>>, rest: Option<Box<Pattern>> },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Expr {
    /// For a call or a member, where its name is.
    pub at: Position,
    pub kind: ExprKind,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ExprKind {
    Undefined,
    Null,
    Bool(bool),
    Number(f64),
    Text(Name),
    /// A whole number of any size, in decimal digits.
    BigInt(Name),
    /// The texts of a template that a function gets, with what was written for them.
    Texts {
        texts: Vec<Name>,
        raw: Vec<Name>,
    },
    /// Text with values in it: one more text than there are values.
    Template {
        texts: Vec<Name>,
        values: Vec<Expr>,
    },
    Regex {
        source: Name,
        flags: Name,
    },
    List(Vec<Item>),
    Object(Vec<Entry>),
    /// An object some of whose members are functions called by reading or changing them.
    ObjectWithAccessors {
        accessors: Arc<Class>,
        entries: Vec<Entry>,
    },
    Function(Arc<Function>),
    Class(Arc<Class>),
    /// JavaScript that does not run here but in the page it is given to.
    InPage(Name),
    /// Something the language has no words for, which matters only if it is reached.
    Gap(Name),
    Name(Name),
    Member {
        object: Box<Expr>,
        key: Box<Expr>,
        optional: bool,
    },
    Call {
        callee: Box<Expr>,
        arguments: Vec<Item>,
        optional: bool,
    },
    /// The end of what an optional member or call skips.
    Chain(Box<Expr>),
    New {
        class: Box<Expr>,
        arguments: Vec<Item>,
    },
    Unary(Unary, Box<Expr>),
    Binary(Binary, Box<Expr>, Box<Expr>),
    Logical(Logical, Box<Expr>, Box<Expr>),
    Conditional(Box<[Expr; 3]>),
    Assign {
        target: Box<Expr>,
        value: Box<Expr>,
    },
    /// Takes a value apart into names of its own, and gives each `targets` what is under its name.
    TakeApart {
        pattern: Pattern,
        targets: Vec<(Name, Expr)>,
        value: Box<Expr>,
    },
    /// Removes a member.
    Delete(Box<Expr>),
    /// `x += y` and the like.
    Update {
        target: Box<Expr>,
        operator: Binary,
        value: Box<Expr>,
        answers_old: bool,
    },
    /// Begins a call and goes on without waiting for it.
    Start(Box<Expr>),
    /// The result of what [`ExprKind::Start`] began, or the value itself.
    Wait(Box<Expr>),
    /// Hands a value to whoever goes through the generator, and answers what they give back.
    Yield(Box<Expr>),
    /// The same with everything there is to go through in a value.
    YieldAll(Box<Expr>),
    /// Evaluates all of them at the same time and answers their results as a list.
    Together(Vec<Item>),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    One(Expr),
    /// All items of a list.
    Spread(Expr),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Entry {
    Field { key: Expr, value: Expr },
    Spread(Expr),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unary {
    Not,
    Negative,
    Number,
    TypeOf,
    Nothing,
    /// All bits the other way round.
    Flip,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Binary {
    Add,
    Subtract,
    Multiply,
    Divide,
    Remainder,
    Power,
    Equal,
    NotEqual,
    /// `==`, for which null and undefined are the same.
    LooselyEqual,
    LooselyNotEqual,
    InstanceOf,
    Less,
    LessOrEqual,
    Greater,
    GreaterOrEqual,
    In,
    BitAnd,
    BitOr,
    BitXor,
    ShiftLeft,
    ShiftRight,
    /// Fills up with zeros.
    ShiftRightUnsigned,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Logical {
    And,
    Or,
    /// The second only if the first is null or undefined.
    Default,
}
