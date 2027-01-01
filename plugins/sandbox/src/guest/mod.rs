//! What runs inside the machine: this same program, as the first process there. It makes the disk ready, passes the network
//! on, and runs what it is told.

mod network;

use std::{
    env,
    ffi::CString,
    fs::{self, File},
    io::{self, Read, Write},
    mem::{size_of, zeroed},
    os::{
        fd::{AsRawFd, FromRawFd, OwnedFd},
        unix::{
            fs::{MetadataExt, chroot},
            process::CommandExt,
        },
    },
    path::{Path, PathBuf},
    process::{Command, ExitStatus, Stdio},
    ptr::null,
    sync::{Mutex, PoisonError},
    thread,
};

use crate::talk::{DISK_MADE, DOOR, ENDED, FREEZE, LAYERS, MAKE_DISK, OUTPUT, PROCESSES, READ_ALL, RUN, SAID};

const PATH: &str = "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin";
/// In this order, as each needs the one before.
pub const MODULES: [&str; 4] = ["overlay", "vsock", "vmw_vsock_virtio_transport_common", "vmw_vsock_virtio_transport"];

/// Never returns: the machine ends with its first process.
pub fn run() -> ! {
    let problem = match start() {
        Ok(never) => match never {},
        Err(problem) => problem,
    };
    // The console, which is what the computer shows if a machine does not answer.
    eprintln!("the machine cannot start: {problem}");
    stop()
}

enum Never {}

fn start() -> io::Result<Never> {
    mount("proc", "/proc", "proc", "")?;
    // Mounted by the kernel already, unless this is the first start.
    let _ = mount("dev", "/dev", "devtmpfs", "");
    let told = fs::read_to_string("/proc/cmdline")?;
    let mut words = told.split_whitespace();
    // SAFETY: nothing else runs yet that could read the environment.
    unsafe { env::set_var("PATH", PATH) };
    if words.clone().any(|word| word == MAKE_DISK) {
        make_disk()?;
        stop();
    }
    MODULES.iter().try_for_each(|name| load(name))?;
    if let Some(most) = words.clone().find_map(|word| word.strip_prefix(PROCESSES)) {
        fs::write("/proc/sys/kernel/threads-max", most)?;
    }
    let layers = words.find_map(|word| word.strip_prefix(LAYERS)?.parse().ok()).unwrap_or(0);
    let own = stack(layers)?;
    mount("sys", "/sys", "sysfs", "")?;
    fs::create_dir_all("/dev/shm")?;
    fs::create_dir_all("/dev/pts")?;
    mount("shm", "/dev/shm", "tmpfs", "mode=1777")?;
    mount("pts", "/dev/pts", "devpts", "mode=620,ptmxmode=666")?;
    mount("run", "/run", "tmpfs", "mode=755")?;
    network::start()?;
    thread::spawn(reap);
    serve(&own)
}

/// Copies what the kernel unpacked into memory to the disk, from which every later start is.
fn make_disk() -> io::Result<()> {
    must(Command::new("mke2fs").args(["-q", "-t", "ext4", "/dev/vda"]))?;
    mount("/dev/vda", "/mnt", "ext4", "")?;
    const MOUNTED: [&str; 4] = ["proc", "sys", "dev", "mnt"];
    for entry in fs::read_dir("/")? {
        let entry = entry?;
        if !MOUNTED.iter().any(|name| entry.file_name() == *name) {
            must(Command::new("cp").arg("-a").arg(entry.path()).arg("/mnt/"))?;
        }
    }
    MOUNTED.iter().try_for_each(|name| fs::create_dir(Path::new("/mnt").join(name)))?;
    fs::write("/mnt/etc/resolv.conf", "nameserver 127.0.0.1\n")?;
    fs::write("/mnt/etc/hosts", "127.0.0.1 localhost sandbox\n")?;
    fs::write("/mnt/etc/hostname", "sandbox\n")?;
    unmount("/mnt")?;
    println!("{DISK_MADE}");
    Ok(())
}

/// Puts the machine's own disk over the one all share, and over those that were kept, which nobody writes to.
fn stack(layers: usize) -> io::Result<File> {
    let disk = |number: usize| format!("/dev/vd{}", (b'a' + number as u8) as char);
    let own = disk(layers + 1);
    mount("layers", "/mnt", "tmpfs", "")?;
    let place = |name: &str| -> io::Result<String> {
        let place = format!("/mnt/{name}");
        fs::create_dir(&place)?;
        Ok(place)
    };
    // The newest is above the others.
    let mut below = Vec::new();
    for number in (1..=layers).rev() {
        let layer = place(&number.to_string())?;
        mount_as(&disk(number), &layer, "ext4", "", libc::MS_RDONLY)?;
        below.push(format!("{layer}/new"));
    }
    below.push("/".to_owned());
    must(Command::new("mke2fs").args(["-q", "-t", "ext4", "-E", "lazy_itable_init=1,lazy_journal_init=1", &own]))?;
    let top = place("own")?;
    mount(&own, &top, "ext4", "")?;
    fs::create_dir(format!("{top}/new"))?;
    fs::create_dir(format!("{top}/work"))?;
    // To freeze it later, when it can no longer be reached by a name.
    let own = File::open(&top)?;
    let all = place("all")?;
    mount("all", &all, "overlay", &format!("lowerdir={},upperdir={top}/new,workdir={top}/work", below.join(":")))?;
    for folder in ["proc", "dev"] {
        mount_as(&format!("/{folder}"), &format!("{all}/{folder}"), "", "", libc::MS_MOVE)?;
    }
    env::set_current_dir(&all)?;
    mount_as(".", "/", "", "", libc::MS_MOVE)?;
    chroot(".")?;
    env::set_current_dir("/")?;
    fs::write("/proc/sys/kernel/hostname", "sandbox")?;
    Ok(own)
}

fn serve(own: &File) -> io::Result<Never> {
    // SAFETY: opens a socket; what it answers is checked before it is owned.
    let door = unsafe { OwnedFd::from_raw_fd(check(libc::socket(libc::AF_VSOCK, libc::SOCK_STREAM | libc::SOCK_CLOEXEC, 0))?) };
    let here = address(libc::VMADDR_CID_ANY, DOOR);
    let size = size_of::<libc::sockaddr_vm>() as libc::socklen_t;
    // SAFETY: the address lives until the call returns, and `size` is its size.
    check(unsafe { libc::bind(door.as_raw_fd(), (&raw const here).cast(), size) })?;
    // SAFETY: takes no pointers.
    check(unsafe { libc::listen(door.as_raw_fd(), 16) })?;
    println!("the machine is ready");
    loop {
        // SAFETY: nobody asks who it is, so there is nothing to write to.
        let visitor = check(unsafe {
            libc::accept4(door.as_raw_fd(), null::<libc::sockaddr>().cast_mut(), null::<u32>().cast_mut(), libc::SOCK_CLOEXEC)
        });
        let Ok(visitor) = visitor else { continue };
        // SAFETY: the kernel just made it, and nobody else has it.
        let visitor = Host(unsafe { File::from_raw_fd(visitor) });
        let own = own.try_clone()?;
        thread::spawn(move || answer(visitor, &own));
    }
}

/// The first piece says what to do: a letter, the time, and a line for the shell.
fn answer(mut host: Host, own: &File) -> io::Result<()> {
    let told = network::next_piece(&mut host)?;
    let (Some(&what), Some(time)) = (told.first(), told.get(1..9)) else { return Ok(()) };
    set_clock(u64::from_le_bytes(time.try_into().unwrap()));
    match what {
        RUN => run_line(host, String::from_utf8_lossy(&told[9..]).as_ref()),
        FREEZE => {
            // SAFETY: takes no pointers.
            unsafe { libc::sync() };
            // From linux/fs.h: _IOWR('X', 119, int). After it, nothing is left to repair for those who may only read.
            const FREEZE_DISK: u32 = 0xC004_5877;
            // SAFETY: the kernel ignores the argument.
            let frozen = check(unsafe { libc::ioctl(own.as_raw_fd(), FREEZE_DISK as _, 0) });
            send(&Mutex::new(host), ENDED, &frozen.map_or(1, |_| 0i32).to_le_bytes())
        }
        READ_ALL => {
            read_all()?;
            send(&Mutex::new(host), ENDED, &0i32.to_le_bytes())
        }
        _ => Ok(()),
    }
}

/// Reads all files, those of the user first, until half of the free memory is full of them.
fn read_all() -> io::Result<()> {
    // SAFETY: all zeros are valid, and the kernel writes only to what is passed.
    let mut about: libc::sysinfo = unsafe { zeroed() };
    // SAFETY: as above.
    check(unsafe { libc::sysinfo(&raw mut about) })?;
    let mut left = about.freeram * u64::from(about.mem_unit) / 2;
    let disk = fs::metadata("/")?.dev();
    let mut folders = vec![PathBuf::from("/"), PathBuf::from("/root")];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
            let Ok(about) = entry.metadata() else { continue };
            if about.is_dir() && about.dev() == disk {
                if entry.path() != Path::new("/root") {
                    folders.push(entry.path());
                }
            } else if about.is_file() && about.len() <= left {
                left -= about.len();
                // One that cannot be read is read later, or never.
                let _ = File::open(entry.path()).and_then(|mut file| io::copy(&mut file, &mut io::sink()));
            }
        }
    }
    Ok(())
}

fn run_line(mut host: Host, line: &str) -> io::Result<()> {
    let out = Mutex::new(host.try_clone()?);
    let mut command = Command::new("/bin/sh");
    command.args(["-c", line]).current_dir("/root").env_clear().env("PATH", PATH).env("HOME", "/root").env("USER", "root");
    command.env("LANG", "C.UTF-8").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).process_group(0);
    // So that `reap` does not take its end away from us.
    let started = {
        let mut ours = OURS.lock().unwrap_or_else(PoisonError::into_inner);
        let started = command.spawn();
        ours.extend(started.as_ref().map(|child| child.id() as i32));
        started
    };
    let mut child = match started {
        Ok(child) => child,
        Err(error) => {
            send(&out, SAID, format!("cannot run a shell: {error}\n").as_bytes())?;
            return send(&out, ENDED, &127i32.to_le_bytes());
        }
    };
    let group = child.id() as i32;
    let (mut input, output, errors) = (child.stdin.take(), child.stdout.take(), child.stderr.take());
    thread::spawn(move || {
        loop {
            match network::next_piece(&mut host) {
                // The program may have closed it, and still run.
                Ok(piece) if piece.is_empty() => input = None,
                Ok(piece) => {
                    if input.as_mut().is_some_and(|input| input.write_all(&piece).is_err()) {
                        input = None;
                    }
                }
                // Nobody waits for it any more.
                Err(_) => {
                    // SAFETY: takes no pointers.
                    unsafe { libc::kill(-group, libc::SIGKILL) };
                    return;
                }
            }
        }
    });
    thread::scope(|scope| {
        scope.spawn(|| copy(output, &out, OUTPUT));
        scope.spawn(|| copy(errors, &out, SAID));
    });
    let code = child.wait().map_or(1, code_of);
    OURS.lock().unwrap_or_else(PoisonError::into_inner).retain(|ours| *ours != group);
    send(&out, ENDED, &code.to_le_bytes())
}

/// As a shell says it.
fn code_of(status: ExitStatus) -> i32 {
    use std::os::unix::process::ExitStatusExt;
    status.code().unwrap_or_else(|| 128 + status.signal().unwrap_or_default())
}

fn copy(from: Option<impl Read>, to: &Mutex<Host>, what: u8) {
    let Some(mut from) = from else { return };
    let mut buffer = vec![0; 32 * 1024];
    while let Ok(count @ 1..) = from.read(&mut buffer) {
        if send(to, what, &buffer[..count]).is_err() {
            break;
        }
    }
}

fn send(to: &Mutex<Host>, what: u8, data: &[u8]) -> io::Result<()> {
    let mut to = to.lock().unwrap_or_else(PoisonError::into_inner);
    network::send_piece(&mut to, &[&[what], data].concat())
}

/// The programs that somebody here waits for.
static OURS: Mutex<Vec<i32>> = Mutex::new(Vec::new());

/// The first process inherits all whose parents ended, and has to take note of their ends.
fn reap() {
    loop {
        // SAFETY: all zeros are a valid `siginfo_t`.
        let mut ended: libc::siginfo_t = unsafe { zeroed() };
        // Looks only, as it may be one of ours.
        // SAFETY: the kernel writes one `siginfo_t`.
        let seen = unsafe { libc::waitid(libc::P_ALL, 0, &raw mut ended, libc::WEXITED | libc::WNOWAIT) };
        if seen == 0 {
            let ours = OURS.lock().unwrap_or_else(PoisonError::into_inner);
            // SAFETY: it was filled in, as something ended.
            let process = unsafe { ended.si_pid() };
            if !ours.contains(&process) {
                // SAFETY: nobody asks how it ended.
                unsafe { libc::waitpid(process, null::<i32>().cast_mut(), libc::WNOHANG) };
                continue;
            }
        }
        // Whoever waits for it takes it soon, or there is nothing to wait for.
        thread::sleep(std::time::Duration::from_millis(20));
    }
}

/// A machine that was kept wakes up at the time when it was.
fn set_clock(nanoseconds: u64) {
    let time = libc::timespec { tv_sec: (nanoseconds / 1_000_000_000) as _, tv_nsec: (nanoseconds % 1_000_000_000) as _ };
    // SAFETY: the time lives until the call returns.
    unsafe { libc::clock_settime(libc::CLOCK_REALTIME, &raw const time) };
}

fn load(name: &str) -> io::Result<()> {
    let file = File::open(format!("/{name}.ko"))?;
    // SAFETY: the text lives until the call returns.
    let loaded = check(unsafe { libc::syscall(libc::SYS_finit_module, file.as_raw_fd(), c"".as_ptr(), 0) } as i32);
    loaded.map(drop).map_err(|error| io::Error::other(format!("cannot load {name}: {error}")))
}

fn mount(what: &str, at: &str, kind: &str, options: &str) -> io::Result<()> {
    mount_as(what, at, kind, options, 0)
}

fn mount_as(what: &str, at: &str, kind: &str, options: &str, flags: libc::c_ulong) -> io::Result<()> {
    let text = |text: &str| CString::new(text).map_err(io::Error::other);
    let (from, to, kind, options) = (text(what)?, text(at)?, text(kind)?, text(options)?);
    // SAFETY: all texts live until the call returns.
    let mounted = check(unsafe { libc::mount(from.as_ptr(), to.as_ptr(), kind.as_ptr(), flags, options.as_ptr().cast()) });
    mounted.map(drop).map_err(|error| io::Error::other(format!("cannot mount {what} at {at}: {error}")))
}

fn unmount(at: &str) -> io::Result<()> {
    let at = CString::new(at).map_err(io::Error::other)?;
    // SAFETY: the text lives until the call returns.
    check(unsafe { libc::umount(at.as_ptr()) }).map(drop)
}

fn must(command: &mut Command) -> io::Result<()> {
    let status = command.status()?;
    if status.success() { Ok(()) } else { Err(io::Error::other(format!("{command:?} ended with {status}"))) }
}

fn stop() -> ! {
    // SAFETY: takes no pointers. A machine without a first process stops as well, so what it answers does not matter.
    unsafe {
        libc::sync();
        libc::reboot(libc::RB_AUTOBOOT);
    }
    std::process::exit(1)
}

fn check(result: libc::c_int) -> io::Result<libc::c_int> {
    if result < 0 { Err(io::Error::last_os_error()) } else { Ok(result) }
}

fn address(computer: u32, port: u32) -> libc::sockaddr_vm {
    // SAFETY: all zeros are a valid address.
    let mut address: libc::sockaddr_vm = unsafe { zeroed() };
    address.svm_family = libc::AF_VSOCK as _;
    address.svm_cid = computer;
    address.svm_port = port;
    address
}

/// A connection with the computer that the machine runs on.
struct Host(File);

impl Host {
    fn connect(port: u32) -> io::Result<Self> {
        // SAFETY: opens a socket; what it answers is checked before it is owned.
        let socket =
            unsafe { File::from_raw_fd(check(libc::socket(libc::AF_VSOCK, libc::SOCK_STREAM | libc::SOCK_CLOEXEC, 0))?) };
        let there = address(libc::VMADDR_CID_HOST, port);
        // SAFETY: the address lives until the call returns, and the size is its own.
        check(unsafe { libc::connect(socket.as_raw_fd(), (&raw const there).cast(), size_of::<libc::sockaddr_vm>() as _) })?;
        Ok(Self(socket))
    }

    fn try_clone(&self) -> io::Result<Self> {
        self.0.try_clone().map(Self)
    }

    /// Ends it for all who have it.
    fn close(&self) -> io::Result<()> {
        // SAFETY: takes no pointers.
        check(unsafe { libc::shutdown(self.0.as_raw_fd(), libc::SHUT_RDWR) }).map(drop)
    }
}

impl Read for Host {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.0.read(buffer)
    }
}

impl Write for Host {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        self.0.write(buffer)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
