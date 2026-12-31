//! `process`, as Node has it in a worker.

use std::{path::Path, rc::Rc, sync::LazyLock, time::Instant};

use everytest_language::Name;

use super::{
    bigint::Big,
    builtins::{argument, print_as_is, to_number},
    journal::{Kind, draw},
    timers,
    value::{Fields, Flow, Native, Stop, Value},
};

pub const METHODS: &[&str] = &["bigint", "cwd", "hrtime", "nextTick", "uptime", "write"];

/// The Node whose behavior this follows.
const VERSION: &str = "24.0.0";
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

pub fn process(directory: &Path, environment: Value) -> Value {
    LazyLock::force(&START);
    let executable: Value = std::env::current_exe().unwrap_or_default().to_string_lossy().as_ref().into();
    let directory: Value = directory.to_string_lossy().as_ref().into();
    let unsupported = |name: &'static str| (name, Value::pure(name, move |_| Err(Stop::gap(format_args!("process.{name}()")))));
    object([
        ("env", environment),
        ("platform", platform().into()),
        ("arch", architecture().into()),
        ("pid", f64::from(std::process::id()).into()),
        ("ppid", f64::from(parent_id()).into()),
        ("argv", Value::list([executable.clone(), executable.clone()])),
        ("execArgv", Value::list([])),
        ("execPath", executable),
        ("version", format!("v{VERSION}").into()),
        ("versions", object([("node", VERSION.into())])),
        ("cwd", Value::pure("cwd", move |_| Ok(directory.clone()))),
        ("uptime", Value::pure("uptime", |_| Ok(uptime().into()))),
        ("hrtime", hrtime()),
        timers::next_tick(),
        ("stdout", object([print_as_is(false)])),
        ("stderr", object([print_as_is(true)])),
        unsupported("on"),
        unsupported("once"),
        unsupported("off"),
        unsupported("exit"),
    ])
}
