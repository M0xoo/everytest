//! `new Proxy(target, handler)`: an object that asks functions of the project what its members are.

use std::rc::Rc;

use everytest_language::Name;

use super::{
    World,
    interpret::{call, member, set_member},
    value::{Flow, Host, Local, Stop, Value},
};

pub struct Proxy {
    target: Value,
    handler: Value,
}

impl Proxy {
    pub fn value(target: Value, handler: Value) -> Value {
        Value::Host(Rc::new(Self { target, handler }))
    }

    /// Asks the handler, or answers nothing if it has no such function.
    async fn ask(&self, world: &Rc<World>, trap: &str, given: Vec<Value>) -> Flow<Option<Value>> {
        let function = member(world, &self.handler, trap).await?;
        if function.is_nothing() {
            return Ok(None);
        }
        let arguments = [self.target.clone()].into_iter().chain(given).collect();
        call(world, &function, Some(self.handler.clone()), arguments).await.map(Some)
    }

    pub async fn member(self: &Rc<Self>, world: &Rc<World>, key: &Value) -> Flow<Value> {
        let itself = Value::Host(Rc::clone(self) as Rc<dyn Host>);
        match self.ask(world, "get", vec![key.clone(), itself]).await? {
            Some(value) => Ok(value),
            None => member(world, &self.target, &key.to_key()).await,
        }
    }

    pub async fn set(self: &Rc<Self>, world: &Rc<World>, key: &Value, value: Value) -> Flow<()> {
        let itself = Value::Host(Rc::clone(self) as Rc<dyn Host>);
        match self.ask(world, "set", vec![key.clone(), value.clone(), itself]).await? {
            Some(_) => Ok(()),
            None => Box::pin(set_member(world, &self.target, key, value)).await,
        }
    }

    pub async fn has(&self, world: &Rc<World>, key: &Value) -> Flow<bool> {
        match self.ask(world, "has", vec![key.clone()]).await? {
            Some(answer) => Ok(answer.is_true()),
            None => Ok(!member(world, &self.target, &key.to_key()).await?.is_nothing()),
        }
    }
}

impl Host for Proxy {
    fn kind(&self) -> &'static str {
        "Proxy"
    }

    fn type_name(&self) -> &'static str {
        self.target.type_name()
    }

    fn call(self: Rc<Self>, world: Rc<World>, method: Name, arguments: Vec<Value>) -> Local<Flow<Value>> {
        Box::pin(async move {
            if !method.is_empty() {
                let function = self.member(&world, &Value::Text(method)).await?;
                return call(&world, &function, Some(Value::Host(self)), arguments).await;
            }
            if !self.target.is_function() {
                return Err(Stop::type_error("this proxy is not a function"));
            }
            match self.ask(&world, "apply", vec![Value::Undefined, Value::list(arguments.clone())]).await? {
                Some(answer) => Ok(answer),
                None => call(&world, &self.target, None, arguments).await,
            }
        })
    }

    fn takes_time(&self, _: &str) -> bool {
        false
    }
}
