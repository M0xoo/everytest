//! Runs machines with Firecracker, as whoever runs EveryTest, without more rights.
//!
//! All machines read one disk that nobody writes to. What a machine writes goes to a disk of its own, which is empty at
//! first. `keep` makes that disk one more that nobody writes to, starts a machine over it and saves that one while it runs,
//! memory and all, so that the next machines go on from there within a moment.

use std::{
    env,
    fs::{self, File},
    io::{self, Read},
    os::fd::AsRawFd,
    path::{Path, PathBuf},
    pin::pin,
    process::Stdio,
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
    time::{Duration, SystemTime},
};

use flate2::read::GzDecoder;
use serde_json::{Value, json};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{UnixListener, UnixStream},
    process::{Child, Command},
    task::JoinHandle,
    time::{Instant, sleep, timeout},
};

use crate::{
    files::{FIRECRACKER, KERNEL, MODULES, SYSTEM, cache, hash, write_whole},
    guest,
    image::{Files, package_data, unpack_kernel, unpack_zstd},
    kept::{self, ABOUT, SPACE, remove_unused, use_now},
    network::{Network, OnLimit},
    options::Options,
    talk::{DISK_MADE, DOOR, FREEZE, LAYERS, MAKE_DISK, OUTSIDE, PROCESSES, READ_ALL, RUN, ended, next_piece, send_piece},
};

pub type Result<T> = std::result::Result<T, String>;
pub type Pipe = UnixStream;
pub type Say<'s> = &'s (dyn Fn(String) + Sync);

/// How long a machine may take to answer first, and to copy its system to the disk.
const STARTS: Duration = Duration::from_secs(60);
const COPIES: Duration = Duration::from_secs(300);
const SIGN_OF_LIFE: Duration = Duration::from_secs(10);
/// The program in the machine that is started first.
const FIRST: &str = "everytest-vm";
/// In MB, for the disk that all share. It takes only as much as is written.
const SHARED: u64 = 8 * 1024;
const CONSOLE: &str = "console=ttyS0 reboot=k panic=1 quiet";

/// What the kernel of this computer does about a weakness of some processors.
const TSA: &str = "/sys/devices/system/cpu/vulnerabilities/tsa";

/// What to tell the kernel of a machine, so that it does the same about it as the one of this computer. By itself it also
/// tries what the processor cannot do without an update, which makes each system call take twice as long.
fn protection(here: &str) -> &'static str {
    if ["Vulnerable", "Vulnerable: No microcode"].contains(&here.trim()) { " tsa=off" } else { "" }
}

/// Why this computer cannot run machines, if it cannot.
pub fn check() -> Result<()> {
    if env::consts::ARCH != "x86_64" {
        return Err(format!("there are no machines for Linux on {} yet, only on x86_64", env::consts::ARCH));
    }
    File::options().read(true).write(true).open("/dev/kvm").map(drop).map_err(|error| match error.kind() {
        io::ErrorKind::NotFound => {
            "this computer offers no virtualization: there is no /dev/kvm. Turn it on in the firmware or, if this is a virtual \
             machine itself, choose one that allows it"
                .to_owned()
        }
        io::ErrorKind::PermissionDenied => {
            "you may not use /dev/kvm. Run `sudo usermod -aG kvm $USER` and sign in again".to_owned()
        }
        _ => format!("cannot use /dev/kvm: {error}"),
    })
}

/// Fails if no sandbox was kept under this name.
pub fn find_kept(name: &str) -> Result<()> {
    let is_there = cache().is_some_and(|machines| machines.join("kept").join(name).join(ABOUT).is_file());
    if is_there { Ok(()) } else { Err(format!("there is no kept sandbox \"{name}\"")) }
}

/// A folder that is removed with whoever uses it. If that one is killed, the next machine removes it.
struct Place {
    path: PathBuf,
    /// Open, so that sockets in it are reached however long its path is.
    folder: File,
    _mine: File,
}

impl Place {
    fn new(machines: &Path) -> io::Result<Self> {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let runs = machines.join("runs");
        fs::create_dir_all(&runs)?;
        for left in fs::read_dir(&runs)?.flatten().map(|left| left.path()) {
            // Whoever holds the lock is alive. One without a lock is just being made, or was left at that very moment.
            if File::open(left.join("lock")).is_ok_and(|lock| lock.try_lock().is_ok()) {
                let _ = fs::remove_dir_all(left);
            }
        }
        let path = runs.join(format!("{}-{}", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed)));
        // From an earlier process with this number.
        let _ = fs::remove_dir_all(&path);
        fs::create_dir(&path)?;
        let mine = File::create(path.join("lock"))?;
        mine.lock()?;
        Ok(Self { folder: File::open(&path)?, path, _mine: mine })
    }

    /// The name of a socket is at most 107 bytes long, so it is reached through the open folder.
    fn socket(&self, name: &str) -> PathBuf {
        PathBuf::from(format!("/proc/self/fd/{}/{name}", self.folder.as_raw_fd()))
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

pub struct Machine {
    // Ended before its folder is removed.
    process: Child,
    outside: JoinHandle<()>,
    place: Place,
    size: Size,
    layers: Vec<PathBuf>,
    network: Arc<Network>,
}

/// What cannot change while a machine runs, so that one that is kept can only go on with the same.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Size {
    processors: u64,
    memory: u64,
    disk: u64,
    processes: u64,
}

impl Drop for Machine {
    fn drop(&mut self) {
        self.outside.abort();
        let _ = self.process.start_kill();
    }
}

impl Machine {
    pub async fn open(options: Options, on_limit: OnLimit, say: Say<'_>) -> Result<Self> {
        check()?;
        let machines = cache().ok_or("there is no home directory to keep machines in")?;
        let base = with_signs_of_life(base(&machines, say), say).await?;
        let size =
            Size { processors: options.processors, memory: options.memory, disk: options.disk, processes: options.processes };
        let network = Arc::new(Network::new(options.network, options.may_leave * 1024 * 1024, on_limit));
        let Some(name) = options.from else { return Self::start(&machines, &base, size, Vec::new(), network).await };
        let kept = machines.join("kept").join(&name);
        use_now(&kept.join(ABOUT));
        let about = fs::read(kept.join(ABOUT)).map_err(|_| format!("there is no kept sandbox \"{name}\""))?;
        let about: Value = serde_json::from_slice(&about).map_err(|error| format!("{} is damaged: {error}", kept.display()))?;
        if about["base"] != json!(base) {
            return Err(format!("the kept sandbox \"{name}\" is of another version"));
        }
        let layers = about["layers"].as_array().into_iter().flatten().filter_map(Value::as_str).map(PathBuf::from).collect();
        if about["size"] == size.about() && kept.join("state").exists() {
            Self::wake(&machines, &kept, size, layers, network).await
        } else {
            // It was saved with another size, which cannot change while it runs.
            Self::start(&machines, &base, size, layers, network).await
        }
    }

    async fn new(machines: &Path, base: Option<&Path>, size: Size, layers: Vec<PathBuf>, network: Arc<Network>) -> Result<Self> {
        let program = base.map_or_else(|| machines.join("firecracker"), |base| base.join("firecracker"));
        let place = Place::new(machines).map_err(|error| format!("cannot make a folder for a machine: {error}"))?;
        let failed = |error: io::Error| format!("cannot start Firecracker: {error}");
        let console = File::create(place.path.join("console")).map_err(failed)?;
        let door = UnixListener::bind(place.socket(&format!("door_{OUTSIDE}"))).map_err(failed)?;
        let mut command = Command::new(program);
        command.args(["--api-sock", "api"]).current_dir(&place.path).env_clear().stdin(Stdio::null());
        command.stdout(console.try_clone().map_err(failed)?).stderr(console).kill_on_drop(true);
        // A terminal sends Ctrl-C to all, but the machine ends when its run does.
        command.process_group(0);
        let ours = std::process::id();
        // SAFETY: only calls that are allowed between fork and exec.
        unsafe {
            command.pre_exec(move || {
                // It ends with this process, however that ends.
                if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL) != 0 || libc::getppid() as u32 != ours {
                    return Err(io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let process = command.spawn().map_err(failed)?;
        let gate = network.clone();
        let outside = tokio::spawn(async move {
            while let Ok((visitor, _)) = door.accept().await {
                let gate = gate.clone();
                tokio::spawn(async move { gate.serve(visitor).await });
            }
        });
        let machine = Self { process, outside, place, size, layers, network };
        let began = Instant::now();
        while UnixStream::connect(machine.place.socket("api")).await.is_err() {
            if began.elapsed() > STARTS {
                return Err(machine.silent("Firecracker does not answer"));
            }
            sleep(Duration::from_millis(1)).await;
        }
        Ok(machine)
    }

    async fn start(machines: &Path, base: &Path, size: Size, layers: Vec<PathBuf>, network: Arc<Network>) -> Result<Self> {
        let machine = Self::new(machines, Some(base), size, layers, network).await?;
        let words =
            format!("{CONSOLE} root=/dev/vda ro init=/{FIRST} {LAYERS}{} {PROCESSES}{}", machine.layers.len(), size.processes);
        let words = words + protection(&fs::read_to_string(TSA).unwrap_or_default());
        machine.make_disk("own.ext4", size.disk)?;
        machine.configure(&base.join(kept::KERNEL), None, &words).await?;
        machine.add_disk("shared", &base.join("disk.ext4"), true).await?;
        for (number, layer) in machine.layers.iter().enumerate() {
            machine.add_disk(&format!("layer{number}"), layer, true).await?;
        }
        // From its folder, so that machines that go on from this one find their own.
        machine.add_disk("own", Path::new("own.ext4"), false).await?;
        machine.ask("PUT", "/vsock", json!({ "guest_cid": 3, "uds_path": "door" })).await?;
        machine.ask("PUT", "/actions", json!({ "action_type": "InstanceStart" })).await?;
        machine.run("true").await?.finish().await?;
        Ok(machine)
    }

    async fn wake(machines: &Path, kept: &Path, size: Size, layers: Vec<PathBuf>, network: Arc<Network>) -> Result<Self> {
        let machine = Self::new(machines, Some(kept), size, layers, network).await?;
        copy_disk(&kept.join("own.ext4"), &machine.place.path.join("own.ext4"))
            .map_err(|error| format!("cannot copy the disk of a kept sandbox: {error}"))?;
        let memory = json!({ "backend_type": "File", "backend_path": kept.join("memory") });
        let saved = json!({ "snapshot_path": kept.join("state"), "mem_backend": memory, "resume_vm": true });
        machine.ask("PUT", "/snapshot/load", saved).await?;
        machine.run("true").await?.finish().await?;
        Ok(machine)
    }

    async fn configure(&self, kernel: &Path, files: Option<&Path>, words: &str) -> Result<()> {
        let size = json!({ "vcpu_count": self.size.processors, "mem_size_mib": self.size.memory, "track_dirty_pages": true });
        self.ask("PUT", "/machine-config", size).await?;
        let mut source = json!({ "kernel_image_path": kernel, "boot_args": words });
        if let Some(files) = files {
            source["initrd_path"] = json!(files);
        }
        self.ask("PUT", "/boot-source", source).await
    }

    async fn add_disk(&self, name: &str, file: &Path, is_shared: bool) -> Result<()> {
        // Which one is the root is said in the words for the kernel.
        let disk = json!({ "drive_id": name, "path_on_host": file, "is_root_device": false, "is_read_only": is_shared });
        self.ask("PUT", &format!("/drives/{name}"), disk).await
    }

    fn make_disk(&self, name: &str, size: u64) -> Result<()> {
        let made = File::create(self.place.path.join(name)).and_then(|file| file.set_len(size * 1024 * 1024));
        made.map_err(|error| format!("cannot make a disk: {error}"))
    }

    /// Asks Firecracker.
    async fn ask(&self, method: &str, path: &str, content: Value) -> Result<()> {
        let content = content.to_string();
        let asked = async {
            let mut api = BufReader::new(UnixStream::connect(self.place.socket("api")).await?);
            let head = format!("{method} {path} HTTP/1.1\r\nHost: localhost\r\nContent-Length: {}\r\n\r\n", content.len());
            api.write_all((head + &content).as_bytes()).await?;
            let mut line = String::new();
            api.read_line(&mut line).await?;
            let code: u16 = line.split(' ').nth(1).and_then(|code| code.parse().ok()).unwrap_or_default();
            let mut length = 0;
            loop {
                line.clear();
                if api.read_line(&mut line).await? <= 2 {
                    break;
                }
                if let Some((name, value)) = line.split_once(':')
                    && name.eq_ignore_ascii_case("content-length")
                {
                    length = value.trim().parse().unwrap_or(0);
                }
            }
            let mut answer = vec![0; length];
            api.read_exact(&mut answer).await?;
            io::Result::Ok((code, String::from_utf8_lossy(&answer).into_owned()))
        };
        match asked.await {
            Ok((200..300, _)) => Ok(()),
            Ok((_, answer)) => Err(self.silent(&format!("Firecracker refuses {path}: {answer}"))),
            Err(error) => Err(self.silent(&format!("Firecracker does not answer: {error}"))),
        }
    }

    /// Tells the machine to do something, once it listens.
    async fn tell(&self, what: u8, line: &str) -> Result<UnixStream> {
        let began = Instant::now();
        loop {
            if let Ok(door) = self.knock().await {
                let mut door = door;
                let time = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_nanos() as u64;
                let told = [&[what], time.to_le_bytes().as_slice(), line.as_bytes()].concat();
                if told.len() > crate::talk::MOST {
                    return Err("the command is too long for a sandbox".to_owned());
                }
                send_piece(&mut door, &told).await.map_err(|error| self.silent(&error.to_string()))?;
                return Ok(door);
            }
            if began.elapsed() > STARTS {
                return Err(self.silent("the machine does not answer"));
            }
            sleep(Duration::from_millis(2)).await;
        }
    }

    async fn knock(&self) -> io::Result<UnixStream> {
        let mut door = UnixStream::connect(self.place.socket("door")).await?;
        door.write_all(format!("CONNECT {DOOR}\n").as_bytes()).await?;
        let mut answer = Vec::new();
        // Byte by byte, as what follows is not ours to take.
        while !answer.ends_with(b"\n") {
            answer.push(door.read_u8().await?);
        }
        if answer.starts_with(b"OK") { Ok(door) } else { Err(io::ErrorKind::ConnectionRefused.into()) }
    }

    pub async fn run(&self, line: &str) -> Result<Running> {
        self.tell(RUN, line).await.map(Running)
    }

    /// Keeps the machine under a name. It ends, as its disk is no longer its own.
    pub async fn keep(mut self, name: &str) -> Result<()> {
        let machines = self.place.path.ancestors().nth(2).unwrap_or(&self.place.path).to_owned();
        let kept = machines.join("kept").join(name);
        if Running(self.tell(FREEZE, "").await?).finish().await? != 0 {
            return Err(self.silent("the disk of the machine cannot be kept"));
        }
        self.process.kill().await.map_err(|error| format!("cannot stop the machine: {error}"))?;
        let failed = |error: io::Error| format!("cannot keep the sandbox: {error}");
        let draft = machines.join("kept").join(format!(".{name}.{}", std::process::id()));
        let _ = fs::remove_dir_all(&draft);
        fs::create_dir_all(&draft).map_err(failed)?;
        let done = self.save(&machines, &draft, &kept).await;
        if done.is_err() {
            let _ = fs::remove_dir_all(&draft);
        }
        done
    }

    async fn save(&self, machines: &Path, draft: &Path, kept: &Path) -> Result<()> {
        let failed = |error: io::Error| format!("cannot keep the sandbox: {error}");
        let layer = machines.join("layers").join(format!("{}.ext4", hash(self.place.path.as_os_str().as_encoded_bytes())));
        let layer = layer.with_file_name(format!("{}-{}", now(), layer.file_name().unwrap_or_default().to_string_lossy()));
        fs::create_dir_all(machines.join("layers")).map_err(failed)?;
        fs::rename(self.place.path.join("own.ext4"), &layer).map_err(failed)?;
        let base = base(machines, &|_| {}).await?;
        let layers: Vec<_> = self.layers.iter().cloned().chain([layer]).collect();
        let next = Self::start(machines, &base, self.size, layers.clone(), self.network.clone()).await?;
        // Files that are in its memory need not be read from the disk in the machines that go on from here.
        if Running(next.tell(READ_ALL, "").await?).finish().await? != 0 {
            return Err(next.silent("the files of the machine cannot be read"));
        }
        next.ask("PATCH", "/vm", json!({ "state": "Paused" })).await?;
        let into =
            json!({ "snapshot_type": "Diff", "snapshot_path": draft.join("state"), "mem_file_path": draft.join("memory") });
        next.ask("PUT", "/snapshot/create", into).await?;
        fs::rename(next.place.path.join("own.ext4"), draft.join("own.ext4")).map_err(failed)?;
        fs::hard_link(base.join("firecracker"), draft.join("firecracker")).map_err(failed)?;
        let about = json!({ "base": base, "layers": layers, "size": self.size.about() });
        fs::write(draft.join(ABOUT), about.to_string()).map_err(failed)?;
        let _ = fs::remove_dir_all(kept);
        fs::rename(draft, kept).map_err(failed)?;
        remove_unused(machines, SPACE);
        Ok(())
    }

    /// `problem`, and what the machine said last.
    fn silent(&self, problem: &str) -> String {
        let said = fs::read(self.place.path.join("console")).unwrap_or_default();
        let said = String::from_utf8_lossy(&said);
        let lines: Vec<_> = said.lines().map(str::trim).filter(|line| !line.is_empty()).collect();
        let last = lines[lines.len().saturating_sub(5)..].iter().map(|line| format!("\n    {line}"));
        problem.to_owned() + &last.collect::<String>()
    }
}

impl Size {
    fn about(self) -> Value {
        json!([self.processors, self.memory, self.disk, self.processes])
    }
}

/// A program that runs in a machine.
pub struct Running(pub Pipe);

impl Running {
    /// Waits for its end, and answers what it ended with.
    pub async fn finish(mut self) -> Result<i32> {
        loop {
            let piece = next_piece(&mut self.0).await.map_err(|error| format!("the machine is gone: {error}"))?;
            if let Some(code) = ended(&piece) {
                return Ok(code);
            }
        }
    }
}

fn now() -> u128 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_nanos()
}

/// Copies only what was written, which is little of a large disk.
fn copy_disk(from: &Path, to: &Path) -> io::Result<()> {
    use std::os::unix::fs::FileExt;
    let (from, to) = (File::open(from)?, File::create_new(to)?);
    let length = from.metadata()?.len() as i64;
    to.set_len(length as u64)?;
    let mut at = 0;
    let mut buffer = vec![0; 256 * 1024];
    while at < length {
        // SAFETY: takes no pointers.
        let start = unsafe { libc::lseek(from.as_raw_fd(), at, libc::SEEK_DATA) };
        if start < 0 {
            // Nothing but holes follow.
            break;
        }
        // SAFETY: takes no pointers.
        let end = unsafe { libc::lseek(from.as_raw_fd(), start, libc::SEEK_HOLE) };
        at = start;
        while at < end {
            let count = buffer.len().min((end - at) as usize);
            from.read_exact_at(&mut buffer[..count], at as u64)?;
            to.write_all_at(&buffer[..count], at as u64)?;
            at += count as i64;
        }
    }
    Ok(())
}

/// Says now and then that `what` goes on, as whoever waits gives up on a sandbox that is silent.
async fn with_signs_of_life<T>(what: impl Future<Output = T>, say: Say<'_>) -> T {
    let since = Instant::now();
    let mut what = pin!(what);
    loop {
        tokio::select! {
            result = &mut what => return result,
            () = sleep(SIGN_OF_LIFE) => say(format!("Still at it, after {} s", since.elapsed().as_secs())),
        }
    }
}

/// The folder with the kernel, Firecracker and the disk that all machines share, made if this version has none yet.
async fn base(machines: &Path, say: Say<'_>) -> Result<PathBuf> {
    let failed = |error: io::Error| format!("cannot make a machine: {error}");
    let program = env::current_exe().and_then(fs::read).map_err(failed)?;
    let base = machines.join(format!("base-{}", &hash(&program)[..16]));
    if base.is_dir() {
        use_now(&base.join(kept::KERNEL));
        return Ok(base);
    }
    fs::create_dir_all(machines).map_err(failed)?;
    // Another run may do the same right now. Waiting for it may take minutes, which only blocks this session.
    let lock = File::create(machines.join("lock")).map_err(failed)?;
    let _lock = tokio::task::spawn_blocking(move || lock.lock().map(|()| lock)).await.map_err(|error| error.to_string())?;
    if base.is_dir() {
        return Ok(base);
    }
    let from = machines.join("from");
    let (firecracker, kernel, modules, system) = tokio::try_join!(
        FIRECRACKER.fetch(&from, say),
        KERNEL.fetch(&from, say),
        MODULES.fetch(&from, say),
        SYSTEM.fetch(&from, say)
    )?;
    say("Making the machine that all sandboxes start from".to_owned());
    let draft = machines.join(".base");
    let _ = fs::remove_dir_all(&draft);
    fs::create_dir(&draft).map_err(failed)?;
    let folder = draft.clone();
    let unpacked = tokio::task::spawn_blocking(move || -> io::Result<()> {
        write_whole(&folder.join(kept::KERNEL), &unpack_kernel(&kernel)?)?;
        let programs = file_of(tar::Archive::new(GzDecoder::new(&firecracker[..])), &["firecracker-v1.19.0-x86_64"])?;
        write_whole(&folder.join("firecracker"), &programs[0])?;
        fs::set_permissions(folder.join("firecracker"), std::os::unix::fs::PermissionsExt::from_mode(0o755))?;
        let mut files = Files::new(Vec::new());
        files.add_folder(&system)?;
        let names = guest::MODULES.map(|name| format!("{name}.ko.zst"));
        let modules = file_of(tar::Archive::new(package_data(&modules)?), &names.each_ref().map(String::as_str))?;
        for (name, module) in guest::MODULES.iter().zip(modules) {
            files.add_program(&format!("{name}.ko"), &unpack_zstd(&module)?)?;
        }
        files.add_program(FIRST, &program)?;
        files.add_devices()?;
        fs::write(folder.join("files"), files.finish()?)
    });
    unpacked.await.map_err(|error| error.to_string())?.map_err(failed)?;
    make_shared_disk(machines, &draft).await?;
    fs::remove_file(draft.join("files")).map_err(failed)?;
    fs::rename(&draft, &base).map_err(failed)?;
    Ok(base)
}

/// The machine makes it itself, so that nobody needs rights or tools here.
async fn make_shared_disk(machines: &Path, draft: &Path) -> Result<()> {
    let size = Size { processors: 1, memory: 1024, disk: SHARED, processes: 4096 };
    let network = Arc::new(Network::new(crate::network::Reach::Hosts(Vec::new()), 0, Box::new(|| ())));
    let mut machine = Machine::new(machines, Some(draft), size, Vec::new(), network).await?;
    machine.make_disk("disk.ext4", SHARED)?;
    let words = format!("{CONSOLE} rdinit=/{FIRST} {MAKE_DISK}");
    machine.configure(&draft.join(kept::KERNEL), Some(&draft.join("files")), &words).await?;
    machine.add_disk("shared", Path::new("disk.ext4"), false).await?;
    machine.ask("PUT", "/actions", json!({ "action_type": "InstanceStart" })).await?;
    let ended = timeout(COPIES, machine.process.wait()).await;
    let said = fs::read_to_string(machine.place.path.join("console")).unwrap_or_default();
    if ended.is_err() || !said.contains(DISK_MADE) {
        return Err(machine.silent("cannot make the disk of a machine"));
    }
    let done = fs::rename(machine.place.path.join("disk.ext4"), draft.join("disk.ext4"));
    done.map_err(|error| format!("cannot keep the disk of a machine: {error}"))
}

/// The files of an archive with these names, wherever they are in it.
fn file_of(mut archive: tar::Archive<impl Read>, names: &[&str]) -> io::Result<Vec<Vec<u8>>> {
    let mut found = vec![None; names.len()];
    for entry in archive.entries()? {
        let mut entry = entry?;
        let name = entry.path()?.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
        if let Some(at) = names.iter().position(|wanted| *wanted == name) {
            let mut content = Vec::new();
            entry.read_to_end(&mut content)?;
            found[at] = Some(content);
        }
    }
    let missing = |(found, name): (Option<_>, &&str)| found.ok_or_else(|| io::Error::other(format!("there is no {name}")));
    found.into_iter().zip(names).map(missing).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_machine_is_protected_like_its_computer() {
        assert_eq!(protection("Vulnerable: No microcode\n"), " tsa=off");
        for here in ["Mitigation: Clear CPU buffers\n", "Not affected\n", ""] {
            assert_eq!(protection(here), "", "{here}");
        }
    }
}
