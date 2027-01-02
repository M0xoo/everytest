//! Crashes of the apps that are tested come to this process. macOS would write a report and show a dialog in front of whoever sits
//! there.

use std::{
    collections::HashMap,
    env,
    ffi::{CStr, CString, OsString, c_char, c_int, c_void},
    io,
    mem::{size_of, size_of_val, zeroed},
    os::unix::ffi::OsStringExt,
    path::Path,
    ptr,
    sync::{LazyLock, Mutex},
    thread,
};

use everytest_plugin_sdk::{PluginError, Result, program};
use libc::{mach_msg_type_number_t, mach_port_t, posix_spawnattr_t};
use tokio::process::Command;

/// Tells this program to become an app instead.
const BECOMES: &str = "--become";
/// More would hide what else a failure tells.
const MOST_CALLS: usize = 12;
const MOST_IMAGES: u32 = 10_000;

type Address = u64;

const RECEIVE: u32 = 1;
const MAKE_SEND: u32 = 20;
const MESSAGE_SENT: i32 = 1;
const MESSAGE_RECEIVED: i32 = 2;
const CRASH: u32 = 1 << 10;
const WITH_THREAD_AND_TASK: c_int = 1;
const WITH_LONG_CODES: u32 = 0x8000_0000;
#[cfg(target_arch = "aarch64")]
const NO_STATE: c_int = 5;
#[cfg(target_arch = "x86_64")]
const NO_STATE: c_int = 13;
const ABOUT_IMAGES: u32 = 17;

unsafe extern "C" {
    static bootstrap_port: mach_port_t;
    static mach_task_self_: mach_port_t;
    fn bootstrap_register(bootstrap: mach_port_t, name: *const c_char, port: mach_port_t) -> c_int;
    fn bootstrap_look_up(bootstrap: mach_port_t, name: *const c_char, port: *mut mach_port_t) -> c_int;
    fn mach_port_allocate(task: mach_port_t, right: u32, port: *mut mach_port_t) -> c_int;
    fn mach_port_insert_right(task: mach_port_t, name: mach_port_t, port: mach_port_t, right: u32) -> c_int;
    fn mach_port_deallocate(task: mach_port_t, name: mach_port_t) -> c_int;
    fn mach_msg(
        message: *mut c_void,
        option: i32,
        sent: u32,
        room: u32,
        from: mach_port_t,
        timeout: u32,
        notify: mach_port_t,
    ) -> c_int;
    fn mach_vm_read_overwrite(task: mach_port_t, from: Address, size: u64, to: Address, read: *mut u64) -> c_int;
    fn pid_for_task(task: mach_port_t, pid: *mut c_int) -> c_int;
    fn task_info(task: mach_port_t, kind: u32, info: *mut c_int, count: *mut mach_msg_type_number_t) -> c_int;
    fn thread_get_state(thread: mach_port_t, kind: c_int, state: *mut u32, count: *mut mach_msg_type_number_t) -> c_int;
    fn posix_spawnattr_setexceptionports_np(
        how: *mut posix_spawnattr_t,
        kinds: u32,
        port: mach_port_t,
        behavior: c_int,
        flavor: c_int,
    ) -> c_int;
}

#[repr(C)]
struct Header {
    bits: u32,
    size: u32,
    remote: mach_port_t,
    local: mach_port_t,
    voucher: mach_port_t,
    id: i32,
}

#[repr(C)]
struct Port {
    name: mach_port_t,
    _rest: [u32; 2],
}

#[repr(C)]
struct Told {
    header: Header,
    _ports: u32,
    thread: Port,
    task: Port,
    _rest: [u32; 64],
}

#[repr(C)]
struct Answer {
    header: Header,
    /// How numbers are written: the lowest byte first.
    numbers: [u8; 8],
    result: c_int,
}

#[derive(Clone)]
struct Image {
    path: String,
    loaded_at: Address,
}

/// What an app was doing when it crashed, and who called that.
type Calls = Vec<(Address, Option<Image>)>;

static CRASHES: LazyLock<Mutex<HashMap<i32, Calls>>> = LazyLock::new(Mutex::default);

/// What apps find us by, once this process listens.
static SERVICE: LazyLock<io::Result<String>> = LazyLock::new(|| {
    let service = format!("dev.everytest.crashes.{}", std::process::id());
    let name = CString::new(service.as_str())?;
    let mut port = 0;
    // SAFETY: writes the new port only, which is ours from then on.
    unsafe {
        right(mach_port_allocate(mach_task_self_, RECEIVE, &raw mut port))?;
        right(mach_port_insert_right(mach_task_self_, port, port, MAKE_SEND))?;
        right(bootstrap_register(bootstrap_port, name.as_ptr(), port))?;
    }
    thread::Builder::new().name("crashes".into()).spawn(move || listen(port))?;
    Ok(service)
});

fn right(answer: c_int) -> io::Result<()> {
    if answer == 0 { Ok(()) } else { Err(io::Error::other(format!("macOS answers {answer:#x}"))) }
}

/// What this program has to be given to become another one, whose crashes come to this process.
pub fn to_become(program: &Path, identifier: &str) -> Result<[OsString; 4]> {
    let service = SERVICE.as_ref().map_err(|error| PluginError::internal(format!("cannot listen for crashes: {error}")))?;
    Ok([BECOMES.into(), service.into(), identifier.into(), program.into()])
}

/// Becomes the program that was asked for, if one was. Answers why that did not work.
pub fn become_another() -> Option<io::Error> {
    let mut given = env::args_os().skip(1);
    if given.next()? != BECOMES {
        return None;
    }
    let given: Vec<CString> = given.filter_map(|word| CString::new(word.into_vec()).ok()).collect();
    let [service, identifier, program @ ..] = &*given else { return Some(io::ErrorKind::InvalidInput.into()) };
    if !identifier.is_empty() {
        // SAFETY: nothing else runs in this process yet.
        unsafe { env::set_var("__CFBundleIdentifier", identifier.to_string_lossy().as_ref()) };
    }
    let mut port = 0;
    // SAFETY: only writes the port.
    if let Err(error) = right(unsafe { bootstrap_look_up(bootstrap_port, service.as_ptr(), &raw mut port) }) {
        return Some(error);
    }
    start(program, port, libc::POSIX_SPAWN_SETEXEC).err()
}

fn start(words: &[CString], port: mach_port_t, flags: c_int) -> io::Result<i32> {
    let program = words.first().ok_or(io::ErrorKind::InvalidInput)?;
    let mut given: Vec<*mut c_char> = words.iter().map(|word| word.as_ptr().cast_mut()).collect();
    given.push(ptr::null_mut());
    let mut pid = 0;
    // SAFETY: the words end in a zero and in a null, and all of it outlives the call.
    let error = unsafe {
        let mut how: posix_spawnattr_t = zeroed();
        libc::posix_spawnattr_init(&raw mut how);
        // Rust ignores this signal, and the program would inherit that.
        let mut usual = zeroed();
        libc::sigemptyset(&raw mut usual);
        libc::sigaddset(&raw mut usual, libc::SIGPIPE);
        libc::posix_spawnattr_setsigdefault(&raw mut how, &raw const usual);
        #[expect(clippy::cast_possible_truncation, reason = "there are no flags that high")]
        libc::posix_spawnattr_setflags(&raw mut how, (flags | libc::POSIX_SPAWN_SETSIGDEF) as i16);
        let behavior = WITH_THREAD_AND_TASK | WITH_LONG_CODES.cast_signed();
        let refused = posix_spawnattr_setexceptionports_np(&raw mut how, CRASH, port, behavior, NO_STATE);
        let environment = *libc::_NSGetEnviron();
        let error = match refused {
            0 => libc::posix_spawn(&raw mut pid, program.as_ptr(), ptr::null(), &raw const how, given.as_ptr(), environment),
            refused => refused,
        };
        libc::posix_spawnattr_destroy(&raw mut how);
        error
    };
    if error == 0 { Ok(pid) } else { Err(io::Error::from_raw_os_error(error)) }
}

fn listen(port: mach_port_t) {
    loop {
        // SAFETY: all of it is numbers.
        let mut told: Told = unsafe { zeroed() };
        // SAFETY: writes no more than there is room for.
        let answer = unsafe { mach_msg((&raw mut told).cast(), MESSAGE_RECEIVED, 0, size_of_val(&told) as u32, port, 0, 0) };
        if answer != 0 {
            continue;
        }
        let mut pid = 0;
        // SAFETY: only writes the number.
        if unsafe { pid_for_task(told.task.name, &raw mut pid) } == 0 {
            let calls = calls(&told);
            CRASHES.lock().unwrap().insert(pid, calls);
        }
        let mut done = Answer {
            header: Header {
                bits: told.header.bits & 0x1f,
                size: size_of::<Answer>() as u32,
                remote: told.header.remote,
                local: 0,
                voucher: 0,
                id: told.header.id + 100,
            },
            numbers: [0, 0, 0, 0, 1, 0, 0, 0],
            result: 0,
        };
        // SAFETY: sends what was made above. The app ends once it has the answer, and macOS takes it for dealt with.
        unsafe {
            mach_msg((&raw mut done).cast(), MESSAGE_SENT, done.header.size, 0, 0, 0, 0);
            mach_port_deallocate(mach_task_self_, told.thread.name);
            mach_port_deallocate(mach_task_self_, told.task.name);
        }
    }
}

/// Reads something of another process that consists of numbers only.
fn read<T: Copy>(task: mach_port_t, from: Address) -> Option<T> {
    let mut read = 0;
    // SAFETY: any bytes are a value of those types, and it writes no more than one.
    let (answer, value) = unsafe {
        let mut value: T = zeroed();
        let to = (&raw mut value) as Address;
        (mach_vm_read_overwrite(task, from, size_of::<T>() as u64, to, &raw mut read), value)
    };
    (answer == 0 && read == size_of::<T>() as u64).then_some(value)
}

fn read_text(task: mach_port_t, from: Address) -> String {
    let letters = (from..from + 1024).map_while(|at| read::<u8>(task, at).filter(|letter| *letter != 0));
    String::from_utf8_lossy(&letters.collect::<Vec<_>>()).into_owned()
}

/// Where a thread is and where its frame is.
fn place(thread: mach_port_t) -> Option<(Address, Address)> {
    #[cfg(target_arch = "aarch64")]
    const REGISTERS: (c_int, usize, usize) = (6, 32, 29);
    #[cfg(target_arch = "x86_64")]
    const REGISTERS: (c_int, usize, usize) = (4, 16, 6);
    let (kind, at, frame) = REGISTERS;
    let mut state = [0_u64; 64];
    let mut count = size_of_val(&state) as u32 / 4;
    // SAFETY: it writes no more than the count.
    let answer = unsafe { thread_get_state(thread, kind, state.as_mut_ptr().cast(), &raw mut count) };
    (answer == 0).then(|| (state[at], state[frame]))
}

fn calls(told: &Told) -> Calls {
    let task = told.task.name;
    let Some((at, mut frame)) = place(told.thread.name) else { return Vec::new() };
    let mut addresses = vec![at];
    while addresses.len() < MOST_CALLS
        && let Some([next, back]) = read::<[Address; 2]>(task, frame)
        && back != 0
    {
        addresses.push(back);
        if next <= frame {
            break;
        }
        frame = next;
    }
    let images = images(task);
    let known = addresses.into_iter().map(|address| {
        // Addresses can be signed, in bits that no address uses.
        let address = address & 0x7fff_ffff_ffff;
        let image = images.iter().filter(|(loaded_at, _)| *loaded_at <= address).max_by_key(|(loaded_at, _)| *loaded_at);
        (address, image.map(|&(loaded_at, path)| Image { path: read_text(task, path), loaded_at }))
    });
    known.collect()
}

/// Where the programs and libraries of a process are, and where their paths are.
fn images(task: mach_port_t) -> Vec<(Address, Address)> {
    let mut about = [0_u64; 3];
    let mut count = 5;
    // SAFETY: it writes no more than the count.
    if unsafe { task_info(task, ABOUT_IMAGES, about.as_mut_ptr().cast(), &raw mut count) } != 0 {
        return Vec::new();
    }
    let Some([_, number]) = read::<[u32; 2]>(task, about[0]) else { return Vec::new() };
    let Some(first) = read::<Address>(task, about[0] + 8) else { return Vec::new() };
    let each = (0..u64::from(number.min(MOST_IMAGES))).map_while(|index| read::<[Address; 3]>(task, first + index * 24));
    each.map(|[loaded_at, path, _]| (loaded_at, path)).collect()
}

/// What an app was doing when it crashed, a line for each call.
pub async fn told_of(pid: i32) -> Vec<String> {
    let calls = CRASHES.lock().unwrap().get(&pid).cloned().unwrap_or_default();
    let mut lines = Vec::new();
    for (address, image) in calls {
        let Some(image) = image else { continue };
        let name = match name_of(address) {
            Some(name) => Some(name),
            None => ask_for_name(address, &image).await,
        };
        let library = Path::new(&image.path).file_name().unwrap_or_default().to_string_lossy();
        lines.push(format!("  {library}: {}", name.unwrap_or_else(|| format!("+{:#x}", address - image.loaded_at))));
    }
    lines
}

/// Libraries of macOS are at the same place in every process.
fn name_of(address: Address) -> Option<String> {
    // SAFETY: only asks, and the names it finds stay where they are.
    unsafe {
        let mut found: libc::Dl_info = zeroed();
        let is_found = libc::dladdr(address as *const c_void, &raw mut found) != 0 && !found.dli_sname.is_null();
        let is_of_macos = is_found && {
            let path = CStr::from_ptr(found.dli_fname).to_string_lossy();
            path.starts_with("/usr/lib/") || path.starts_with("/System/")
        };
        is_of_macos.then(|| CStr::from_ptr(found.dli_sname).to_string_lossy().into_owned())
    }
}

async fn ask_for_name(address: Address, image: &Image) -> Option<String> {
    let mut command = Command::new("/usr/bin/atos");
    command.arg("-o").arg(&image.path).arg("-l").arg(format!("{:#x}", image.loaded_at)).arg(format!("{address:#x}"));
    let answer = program::output(&mut command).await.ok()?;
    let name = String::from_utf8_lossy(&answer.stdout).trim().to_owned();
    (!name.is_empty() && !name.starts_with("0x")).then_some(name)
}

#[cfg(test)]
mod tests {
    use super::{CRASHES, SERVICE, bootstrap_look_up, bootstrap_port, start, told_of};
    use std::ffi::CString;

    /// Not `/bin/sh`: macOS may keep the crash of its own programs to itself.
    #[test]
    #[ignore = "is the program that crashes in the test below"]
    fn crashes() {
        std::process::abort();
    }

    #[tokio::test]
    async fn a_crash_comes_here() {
        let service = CString::new(SERVICE.as_ref().unwrap().as_str()).unwrap();
        let mut port = 0;
        // SAFETY: only writes the port.
        assert_eq!(unsafe { bootstrap_look_up(bootstrap_port, service.as_ptr(), &raw mut port) }, 0);
        let itself = std::env::current_exe().unwrap();
        let words =
            [itself.to_str().unwrap(), "--ignored", "--exact", "crash::tests::crashes"].map(|word| CString::new(word).unwrap());
        let pid = start(&words, port, 0).unwrap();
        let mut status = 0;
        // SAFETY: only writes the status.
        assert_eq!(unsafe { libc::waitpid(pid, &raw mut status, 0) }, pid);
        assert_eq!(libc::WTERMSIG(status), libc::SIGABRT);
        assert!(CRASHES.lock().unwrap().contains_key(&pid));
        let calls = told_of(pid).await;
        assert!(calls.iter().any(|call| call.contains("libsystem_kernel")), "{calls:?}");
    }
}
