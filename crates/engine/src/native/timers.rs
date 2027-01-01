//! `setTimeout` and its relatives.

use std::{cell::Cell, rc::Rc, time::Duration};

use everytest_language::Name;
use everytest_protocol::phase;
use tokio::{
    sync::Notify,
    time::{Instant, sleep},
};

use super::{
    World,
    interpret::call_on_and_wait,
    value::{Flow, Host, Local, Stop, Value},
};

struct Timer {
    is_over: Cell<bool>,
    ended: Notify,
}

impl Timer {
    fn stop(&self) {
        self.is_over.set(true);
        self.ended.notify_one();
    }
}

impl Host for Timer {
    fn kind(&self) -> &'static str {
        "Timeout"
    }

    fn call(self: Rc<Self>, _: Rc<World>, method: Name, _: Vec<Value>) -> Local<Flow<Value>> {
        let outcome = match &*method {
            // Nothing here keeps a run from ending.
            "ref" | "unref" => Ok(Value::Host(self)),
            "hasRef" => Ok((!self.is_over.get()).into()),
            "close" => {
                self.stop();
                Ok(Value::Host(self))
            }
            _ => Err(Stop::gap(format_args!("timeout.{method}()"))),
        };
        Box::pin(std::future::ready(outcome))
    }
}

/// A loop lets others go on, also in the middle of what a program does at once. A timer comes after all of that, and after
/// what was asked to be next.
async fn finished(world: &World) {
    while world.is_looping.get() {
        while world.is_looping.get() {
            tokio::task::yield_now().await;
        }
        tokio::task::yield_now().await;
    }
}

/// Calls a function later: once, or again and again.
fn starter(name: &'static str, has_delay: bool, repeats: bool) -> (&'static str, Value) {
    let start = move |world: Rc<World>, mut arguments: Vec<Value>| {
        let timer = Rc::new(Timer { is_over: Cell::default(), ended: Notify::new() });
        let body = if arguments.is_empty() { Value::Undefined } else { arguments.remove(0) };
        let delay = if has_delay && !arguments.is_empty() { arguments.remove(0).to_number() } else { 0.0 };
        let delay = Duration::try_from_secs_f64(delay / 1000.0).unwrap_or_default();
        let delay = if repeats { delay.max(Duration::from_millis(1)) } else { delay };
        let running = Rc::clone(&timer);
        let this = (name != "nextTick").then(|| Value::Host(Rc::clone(&timer) as _));
        let began = Instant::now();
        super::steps::spawn(async move {
            loop {
                // Without a delay it is next, also before a timer whose time was up meanwhile.
                if has_delay {
                    tokio::select! {
                        () = sleep(delay) => {}
                        () = running.ended.notified() => {}
                    }
                    finished(&world).await;
                }
                if running.is_over.get() {
                    return;
                }
                running.is_over.set(!repeats);
                if !repeats && has_delay {
                    super::steps::note(&world, phase::SLEEP, began);
                }
                if let Err(stop) = call_on_and_wait(&world, &body, this.clone(), arguments.clone()).await {
                    world.blame(stop);
                }
                if running.is_over.get() {
                    return;
                }
            }
        });
        std::future::ready(Ok(Value::Host(timer)))
    };
    (name, Value::native(name, start))
}

fn stopper(name: &'static str) -> (&'static str, Value) {
    let stop = |arguments: &[Value]| {
        if let Some(timer) = arguments.first().and_then(Value::as_host::<Timer>) {
            timer.stop();
        }
        Ok(Value::Undefined)
    };
    (name, Value::pure(name, stop))
}

pub fn next_tick() -> (&'static str, Value) {
    starter("nextTick", false, false)
}

pub fn members() -> [(&'static str, Value); 6] {
    [
        starter("setTimeout", true, false),
        starter("setInterval", true, true),
        starter("setImmediate", false, false),
        stopper("clearTimeout"),
        stopper("clearInterval"),
        stopper("clearImmediate"),
    ]
}
