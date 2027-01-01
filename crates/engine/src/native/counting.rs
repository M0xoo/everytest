//! Functions of a test that go through the numbers of an array in Node, such as the pixels of a picture. Node is where
//! the array is and where a loop over millions of numbers takes no time, so those that can run there do.

use std::rc::Rc;

use everytest_language::{Block, Expr, ExprKind, Function, Item, Name, Pattern, StmtKind};

use super::{
    World,
    bridge::{self, Remote},
    handles,
    value::{Flow, Scope, Value},
    web::Bytes,
};

/// So many turns of a loop are over here before Node has an answer.
pub const FEW: u32 = 1000;

/// Whether a function is given an array that is in Node, and changes nothing but variables of its own.
pub fn only_looks(function: &Function, scope: &Scope, arguments: &[Value]) -> bool {
    let is_plain =
        |value: &Value| matches!(value, Value::Undefined | Value::Null | Value::Bool(_) | Value::Number(_) | Value::Text(_));
    let is_array = |value: &Value| {
        value.as_host::<Remote>().is_some_and(|remote| remote.has_numbers()) || value.as_host::<Bytes>().is_some()
    };
    let mut reader = Reader { scope, names: Vec::new(), has_loop: false };
    arguments.iter().any(is_array)
        && arguments.iter().all(|value| is_plain(value) || is_array(value))
        && reader.function(function)
        && reader.has_loop
}

/// What such a function answers in Node, if that is a plain value.
pub async fn answer(world: &Rc<World>, function: &Function, scope: &Scope, arguments: &[Value]) -> Flow<Option<Value>> {
    let Ok(code) = handles::code_in(world, function, scope) else { return Ok(None) };
    bridge::count(world, &code, arguments).await
}

/// Whether code only looks at what it is given and changes nothing but variables of its own.
struct Reader<'a> {
    scope: &'a Scope,
    /// The variables of the function that are known at this point.
    names: Vec<Name>,
    has_loop: bool,
}

impl Reader<'_> {
    fn function(&mut self, function: &Function) -> bool {
        !function.is_async
            && !function.is_generator
            && function.rest.is_none()
            && function.parameters.iter().all(|parameter| parameter.default.is_none() && self.declare(&parameter.pattern))
            && self.block(&function.body)
    }

    fn declare(&mut self, pattern: &Pattern) -> bool {
        let Pattern::Name(name) = pattern else { return false };
        self.names.push(Name::clone(name));
        true
    }

    fn block(&mut self, block: &Block) -> bool {
        let known = self.names.len();
        let is_fine = block.iter().all(|statement| self.statement(&statement.kind));
        self.names.truncate(known);
        is_fine
    }

    fn statement(&mut self, statement: &StmtKind) -> bool {
        match statement {
            StmtKind::Expr(value) | StmtKind::Return(Some(value)) => self.expression(value),
            StmtKind::Let { pattern, value } => {
                value.as_ref().is_none_or(|value| self.expression(value)) && self.declare(pattern)
            }
            StmtKind::If { condition, then, otherwise } => {
                self.expression(condition) && self.block(then) && self.block(otherwise)
            }
            StmtKind::Loop { condition, after, body, .. } => {
                self.has_loop = true;
                [condition, after].into_iter().flatten().all(|value| self.expression(value)) && self.block(body)
            }
            StmtKind::Block(body) => self.block(body),
            StmtKind::Return(None) | StmtKind::Break(None) | StmtKind::Continue => true,
            _ => false,
        }
    }

    fn expression(&self, expr: &Expr) -> bool {
        match &expr.kind {
            ExprKind::Undefined | ExprKind::Null | ExprKind::Bool(_) | ExprKind::Number(_) | ExprKind::Text(_) => true,
            ExprKind::Name(_) => self.is_own(expr),
            ExprKind::Member { object, key, .. } => self.expression(object) && self.expression(key),
            ExprKind::Unary(_, value) => self.expression(value),
            ExprKind::Binary(_, a, b) | ExprKind::Logical(_, a, b) => self.expression(a) && self.expression(b),
            ExprKind::Conditional(parts) => parts.iter().all(|part| self.expression(part)),
            ExprKind::Assign { target, value } | ExprKind::Update { target, value, .. } => {
                self.is_own(target) && self.expression(value)
            }
            ExprKind::Call { callee, arguments, .. } => {
                self.is_of_math(callee)
                    && arguments.iter().all(|argument| matches!(argument, Item::One(value) if self.expression(value)))
            }
            _ => false,
        }
    }

    fn is_own(&self, expr: &Expr) -> bool {
        matches!(&expr.kind, ExprKind::Name(name) if self.names.contains(name))
    }

    /// `Math.abs` and the like.
    fn is_of_math(&self, callee: &Expr) -> bool {
        let ExprKind::Member { object, key, .. } = &callee.kind else { return false };
        let (ExprKind::Name(object), ExprKind::Text(key)) = (&object.kind, &key.kind) else { return false };
        &**object == "Math"
            && &**key != "random"
            && !self.names.contains(object)
            && matches!(self.scope.get(object), Some(Value::Native(native)) if native.name == "Math")
    }
}
