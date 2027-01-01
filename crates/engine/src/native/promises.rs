//! `Promise`: things that go on at the same time.

use std::{future::poll_fn, rc::Rc, task::Poll};

use super::{
    World,
    builtins::{argument, error, iterate},
    interpret::{call, call_and_wait, finish, start},
    value::{Fields, Flow, Promise, Stop, Value},
};

/// What the outcomes of several promises make together.
#[derive(Clone, Copy)]
enum Combination {
    All,
    AllSettled,
    Any,
    Race,
}

impl Combination {
    /// The answer as soon as there is one. `None` stands for a promise that goes on.
    fn answer(self, outcomes: &[Option<Flow<Value>>]) -> Option<Flow<Value>> {
        let mut settled = outcomes.iter().flatten();
        // What the engine cannot do is no result.
        if let Some(Err(stop)) = settled.clone().find(|outcome| matches!(outcome, Err(stop) if !matches!(stop, Stop::Thrown(_))))
        {
            return Some(Err(stop.clone()));
        }
        let early = match self {
            Self::All => settled.find(|outcome| outcome.is_err()),
            Self::AllSettled => None,
            Self::Any => settled.find(|outcome| outcome.is_ok()),
            Self::Race => settled.next(),
        };
        if early.is_some() || matches!(self, Self::Race) {
            return early.cloned();
        }
        let every: Vec<_> = outcomes.iter().map(Option::as_ref).collect::<Option<_>>()?;
        Some(match self {
            Self::Any => Err(Stop::Thrown(error("AggregateError", "All promises were rejected"))),
            Self::AllSettled => Ok(Value::list(every.into_iter().map(describe))),
            Self::All | Self::Race => every.into_iter().cloned().collect::<Flow<Vec<_>>>().map(Value::list),
        })
    }
}

fn describe(outcome: &Flow<Value>) -> Value {
    let (status, name, value) = match outcome {
        Ok(value) => ("fulfilled", "value", value.clone()),
        Err(Stop::Thrown(reason)) => ("rejected", "reason", reason.clone()),
        Err(_) => ("rejected", "reason", Value::Undefined),
    };
    Value::object(Fields::from_iter([("status".into(), status.into()), (name.into(), value)]))
}

async fn combine(world: &Rc<World>, combination: Combination, promises: Value) -> Flow<Value> {
    let mut waits: Vec<_> = iterate(&promises)?.into_iter().map(|value| Box::pin(finish(world, value))).collect();
    let mut outcomes: Vec<Option<Flow<Value>>> = waits.iter().map(|_| None).collect();
    poll_fn(|context| {
        for (wait, outcome) in waits.iter_mut().zip(&mut outcomes) {
            if outcome.is_none()
                && let Poll::Ready(settled) = wait.as_mut().poll(context)
            {
                *outcome = Some(settled);
            }
        }
        combination.answer(&outcomes).map_or(Poll::Pending, Poll::Ready)
    })
    .await
}

/// A promise with the functions that settle it.
fn open() -> (Value, Value, Value) {
    let promise = Rc::new(Promise::default());
    let settle = |make: fn(Value) -> Flow<Value>| {
        let promise = Rc::clone(&promise);
        Value::pure("settle", move |arguments| {
            promise.settle(make(argument(arguments, 0)));
            Ok(Value::Undefined)
        })
    };
    let (resolve, reject) = (settle(Ok), settle(|error| Err(Stop::Thrown(error))));
    (Value::Promise(promise), resolve, reject)
}

/// `new Promise(...)`
pub async fn construct(world: &Rc<World>, run: &Value) -> Flow<Value> {
    settle_with(world, run, None).await
}

/// A promise for what an object with a `then` of its own stands for.
pub async fn adopt(world: &Rc<World>, object: Value, then: &Value) -> Flow<Value> {
    settle_with(world, then, Some(object)).await
}

async fn settle_with(world: &Rc<World>, run: &Value, this: Option<Value>) -> Flow<Value> {
    let (promise, resolve, reject) = open();
    match call(world, run, this, vec![resolve, reject.clone()]).await {
        Err(Stop::Thrown(error)) => drop(call(world, &reject, None, vec![error]).await?),
        other => drop(other?),
    }
    Ok(promise)
}

fn settled(outcome: Flow<Value>) -> Value {
    let promise = Promise::default();
    promise.settle(outcome);
    Value::Promise(Rc::new(promise))
}

/// The members of `Promise` itself.
pub fn members() -> Vec<(&'static str, Value)> {
    let combined = |name: &'static str, combination: Combination| {
        let run = move |world: Rc<World>, arguments: Vec<Value>| async move {
            let begun = Rc::clone(&world);
            let work = Box::pin(async move { combine(&world, combination, argument(&arguments, 0)).await });
            Ok(Value::Promise(start(&begun, work).await))
        };
        (name, Value::native(name, run))
    };
    vec![
        combined("all", Combination::All),
        combined("allSettled", Combination::AllSettled),
        combined("any", Combination::Any),
        combined("race", Combination::Race),
        (
            "resolve",
            Value::pure("resolve", |arguments| {
                let value = argument(arguments, 0);
                Ok(if matches!(value, Value::Promise(_)) { value } else { settled(Ok(value)) })
            }),
        ),
        ("reject", Value::pure("reject", |arguments| Ok(settled(Err(Stop::Thrown(argument(arguments, 0))))))),
        (
            "withResolvers",
            Value::pure("withResolvers", |_| {
                let (promise, resolve, reject) = open();
                Ok(Value::object(Fields::from_iter([
                    ("promise".into(), promise),
                    ("resolve".into(), resolve),
                    ("reject".into(), reject),
                ])))
            }),
        ),
    ]
}

/// The same functions, but whoever calls one has to wait for its answer.
pub fn waiting(functions: &Value) -> Value {
    let Value::Object(object) = functions else { return Value::Undefined };
    let functions = object.fields.borrow();
    let waiting = functions.iter().map(|(name, function)| {
        let function = function.clone();
        let native = Value::native("waiting", move |world, arguments| {
            let function = function.clone();
            async move { call_and_wait(&world, &function, arguments).await }
        });
        (name.clone(), native)
    });
    Value::object(waiting.collect())
}
