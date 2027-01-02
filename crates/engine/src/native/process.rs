//! `process`, as Node has it in a worker.

use std::{
    path::Path,
    rc::Rc,
    sync::LazyLock,
    time::{Duration, Instant},
};

use everytest_language::Name;
use tokio::time::timeout;

use super::{
    World,
    bigint::Big,
    builtins::{argument, print_as_is, to_number},
    interpret::call_and_wait,
    journal::{Kind, draw},
    timers,
    value::{Fields, Flow, Native, Stop, Value},
};
use crate::node;

pub const METHODS: &[&str] = &["bigint", "cwd", "hrtime", "kill", "nextTick", "uptime", "write"];

/// The Node whose behavior this follows.
const VERSION: &str = "24.0.0";
/// How long one listener to the exit may take.
const EXIT_TIME: Duration = Duration::from_secs(5);
static START: LazyLock<Instant> = LazyLock::new(Instant::now);

/// The system, by the name Node has for it.
pub fn platform() -> &'static str {
    match std::env::consts::OS {
        "macos" => "darwin",
        "windows" => "win32",
        other => other,
    }
}

fn architecture() -> &'static str {
    match std::env::consts::ARCH {
        "aarch64" => "arm64",
        "x86_64" => "x64",
        "x86" => "ia32",
        other => other,
    }
}

fn object<const COUNT: usize>(fields: [(&'static str, Value); COUNT]) -> Value {
    Value::object(fields.into_iter().map(|(name, value)| (Name::from(name), value)).collect())
}

fn uptime() -> f64 {
    draw(Kind::Time, || START.elapsed().as_secs_f64())
}

/// Seconds and nanoseconds, since the time in the first argument if there is one.
fn time(arguments: &[Value]) -> Flow<Value> {
    let now = uptime();
    let since = match argument(arguments, 0) {
        Value::Undefined => 0.0,
        Value::List(before) => {
            let before = before.borrow();
            to_number(&argument(&before, 0)) + to_number(&argument(&before, 1)) / 1e9
        }
        other => return Err(Stop::type_error(format!("The \"time\" argument must be an array, not {}", other.show()))),
    };
    let passed = now - since;
    Ok(Value::list([passed.floor().into(), (passed.fract() * 1e9).round().into()]))
}

fn hrtime() -> Value {
    let bigint = Value::pure("bigint", |_| Big::from(&[(uptime() * 1e9).round().into()]));
    Value::Native(Rc::new(Native {
        name: "hrtime",
        body: Box::new(|_, arguments| Box::pin(std::future::ready(time(&arguments)))),
        members: Fields::from_iter([(Name::from("bigint"), bigint)]),
    }))
}

const SIGNALS: &[(&str, i32)] = &[
    #[cfg(unix)]
    ("SIGHUP", libc::SIGHUP),
    #[cfg(unix)]
    ("SIGINT", libc::SIGINT),
    #[cfg(unix)]
    ("SIGQUIT", libc::SIGQUIT),
    #[cfg(unix)]
    ("SIGKILL", libc::SIGKILL),
    #[cfg(unix)]
    ("SIGUSR1", libc::SIGUSR1),
    #[cfg(unix)]
    ("SIGUSR2", libc::SIGUSR2),
    #[cfg(unix)]
    ("SIGTERM", libc::SIGTERM),
    #[cfg(unix)]
    ("SIGCONT", libc::SIGCONT),
    #[cfg(unix)]
    ("SIGSTOP", libc::SIGSTOP),
];

fn kill(arguments: &[Value]) -> Flow<Value> {
    let id = match argument(arguments, 0) {
        // Anything else would become 0, which means ourselves.
        Value::Number(id) if id.fract() == 0.0 && id.abs() <= f64::from(i32::MAX) => id as i32,
        other => return Err(Stop::type_error(format!("The \"pid\" argument must be of type number. Received {}", other.show()))),
    };
    let signal = match argument(arguments, 1) {
        Value::Undefined => signal_named("SIGTERM"),
        Value::Text(name) => signal_named(&name),
        number => Some(to_number(&number) as i32),
    };
    let Some(signal) = signal else {
        return Err(Stop::gap(format_args!("process.kill() with {}", argument(arguments, 1).show())));
    };
    send(id, signal)
}

fn signal_named(name: &str) -> Option<i32> {
    SIGNALS.iter().find(|(known, _)| *known == name).map(|(_, signal)| *signal)
}

#[cfg(unix)]
fn send(id: i32, signal: i32) -> Flow<Value> {
    // SAFETY: has no other effect on us than the signal, which the test asked for.
    if unsafe { libc::kill(id, signal) } == 0 {
        return Ok(true.into());
    }
    let code = match std::io::Error::last_os_error().raw_os_error() {
        Some(libc::ESRCH) => "ESRCH",
        Some(libc::EPERM) => "EPERM",
        _ => "EINVAL",
    };
    let stop = Stop::error(format!("kill {code}"));
    if let Stop::Thrown(Value::Error(error)) = &stop {
        error.members.borrow_mut().extend([(Name::from("code"), code.into()), ("syscall".into(), "kill".into())]);
    }
    Err(stop)
}

#[cfg(windows)]
fn send(_: i32, _: i32) -> Flow<Value> {
    Err(Stop::gap("process.kill()"))
}

#[cfg(unix)]
use std::os::unix::process::parent_id;

#[cfg(windows)]
fn parent_id() -> u32 {
    use windows::Win32::{
        Foundation::CloseHandle,
        System::Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
        },
    };
    let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
    // SAFETY: the list is open until the end, and `entry` says how large it is.
    unsafe {
        let Ok(list) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return 0 };
        let mut found = Process32FirstW(list, &raw mut entry);
        while found.is_ok() && entry.th32ProcessID != std::process::id() {
            found = Process32NextW(list, &raw mut entry);
        }
        let _ = CloseHandle(list);
        if found.is_ok() { entry.th32ParentProcessID } else { 0 }
    }
}

/// `process.on('exit', ...)` and its like.
fn listening(name: &'static str, change: fn(&mut Vec<Value>, Value)) -> (&'static str, Value) {
    let body = move |world: Rc<World>, arguments: Vec<Value>| {
        let event = argument(&arguments, 0).to_text();
        std::future::ready(if &*event == "exit" {
            change(&mut world.at_exit.borrow_mut(), argument(&arguments, 1));
            Ok(world.globals.get("process").unwrap_or_default())
        } else {
            Err(Stop::gap(format_args!("process.{name}(\"{event}\")")))
        })
    };
    (name, Value::native(name, body))
}

fn listen(listeners: &mut Vec<Value>, function: Value) {
    listeners.push(function);
}

/// Tells whoever listens that the worker ends, and answers what went wrong.
pub async fn exit(world: &Rc<World>) -> Vec<Stop> {
    let mut problems = Vec::new();
    for listener in world.at_exit.take() {
        match timeout(EXIT_TIME, call_and_wait(world, &listener, vec![0.0.into()])).await {
            Ok(outcome) => problems.extend(outcome.err()),
            Err(_) => problems.push(Stop::error("a listener to the exit of the process did not come to an end")),
        }
    }
    problems
}

/// Says which Node there is, for tests that start one. It takes the environment to know it.
pub fn name_node(world: &World) {
    let Value::Object(environment) = &world.environment else { return };
    let told = |name: &str| environment.get(name).map(|value| value.to_text().to_string());
    let program = node::program(told(node::NAMED).as_deref());
    let place = node::locate(&program, &told("PATH").unwrap_or_default(), &world.directory);
    let place: Value = place.map_or(program, |place| place.to_string_lossy().into_owned()).into();
    let Some(Value::Object(process)) = world.globals.get("process") else { return };
    let executable: Value = std::env::current_exe().unwrap_or_default().to_string_lossy().as_ref().into();
    let named = [("argv", Value::list([place.clone(), executable])), ("execPath", place)];
    process.fields.borrow_mut().extend(named.map(|(name, value)| (Name::from(name), value)));
}

pub fn process(directory: &Path, environment: Value) -> Value {
    LazyLock::force(&START);
    let directory: Value = directory.to_string_lossy().as_ref().into();
    let unsupported = |name: &'static str| (name, Value::pure(name, move |_| Err(Stop::gap(format_args!("process.{name}()")))));
    object([
        ("env", environment),
        ("platform", platform().into()),
        ("arch", architecture().into()),
        ("pid", f64::from(std::process::id()).into()),
        ("ppid", f64::from(parent_id()).into()),
        ("execArgv", Value::list([])),
        ("version", format!("v{VERSION}").into()),
        ("versions", object([("node", VERSION.into())])),
        ("cwd", Value::pure("cwd", move |_| Ok(directory.clone()))),
        ("uptime", Value::pure("uptime", |_| Ok(uptime().into()))),
        ("hrtime", hrtime()),
        ("kill", Value::pure("kill", kill)),
        timers::next_tick(),
        ("stdout", object([print_as_is(false)])),
        ("stderr", object([print_as_is(true)])),
        listening("on", listen),
        listening("once", listen),
        listening("off", |listeners, function| {
            if let Some(at) = listeners.iter().rposition(|known| known.is_identical(&function)) {
                listeners.remove(at);
            }
        }),
        unsupported("exit"),
    ])
}
