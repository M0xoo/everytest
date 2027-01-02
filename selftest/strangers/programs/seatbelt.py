#!/usr/bin/env python3
"""EveryTest sandbox plugin: each machine is a folder, its programs run under sandbox-exec.

The same file is also the watchdog of one machine (--watch): a process of its own that ends the
machine's programs and removes its files when the plugin closes the pipe to it, or dies.
"""
import base64, ctypes, fcntl, json, os, queue, re, shutil, signal, stat, subprocess, sys, threading, time, uuid

SANDBOX_EXEC = "/usr/bin/sandbox-exec"
DAYS_KEPT = 7
OPTIONS = [
    {"name": "folder", "description": "Where the machines are"},
    {"name": "from", "description": "The kept machine to begin as"},
]


class Refused(Exception):
    def __init__(self, message, code="invalid"):
        super().__init__(message)
        self.code = code


def log(text):
    print(f"seatbelt: {text}", file=sys.stderr, flush=True)


# ---------------------------------------------------------------- which processes are a machine's

libc = ctypes.CDLL("/usr/lib/libSystem.dylib", use_errno=True)
libc.sandbox_check.argtypes = [ctypes.c_int, ctypes.c_char_p, ctypes.c_int]
NAME_FILTER, NO_REPORT = 2, ctypes.c_int.in_dll(libc, "SANDBOX_CHECK_NO_REPORT").value


def may_look_up(pid, name):
    return libc.sandbox_check(pid, b"mach-lookup", NAME_FILTER | NO_REPORT, ctypes.c_char_p(name.encode())) == 0


def processes_of(mark):
    """Every process whose sandbox is the one with this mark, however it was started or detached."""
    pids = (ctypes.c_int * 65536)()
    count = libc.proc_listallpids(pids, ctypes.sizeof(pids))
    return [pid for pid in pids[:max(count, 0)]
            if pid > 1 and pid != os.getpid()
            and libc.sandbox_check(pid, None, 0) == 1
            and may_look_up(pid, mark) and not may_look_up(pid, mark + ".not")]


def end_processes(mark):
    for _ in range(100):
        found = processes_of(mark)
        if not found:
            return True
        for pid in found:
            try:
                os.kill(pid, signal.SIGKILL)
            except OSError:
                pass
        time.sleep(0.02)
    log(f"could not end {processes_of(mark)}")
    return False


# ---------------------------------------------------------------- files

def remove(path):
    def unlock(function, name, _):
        try:
            for item in (os.path.dirname(name), name):
                if not os.path.islink(item):
                    os.chflags(item, 0)
                    os.chmod(item, 0o700)
            function(name)
        except OSError as error:
            log(f"could not remove {name}: {error}")
    if os.path.lexists(path):
        shutil.rmtree(path, onexc=unlock)


def clone(source, target):
    """A copy on write where APFS can, so that keeping and beginning from a machine is quick."""
    if libc.clonefile(source.encode(), target.encode(), 0) != 0:
        shutil.copy2(source, target, follow_symlinks=False)


def copy_tree(source, target):
    def special(directory, names):
        kinds = (stat.S_ISREG, stat.S_ISDIR, stat.S_ISLNK)
        return [n for n in names if not any(k(os.lstat(os.path.join(directory, n)).st_mode) for k in kinds)]
    shutil.copytree(source, target, symlinks=True, ignore=special, copy_function=clone)


def locked(path, wait):
    handle = os.open(path, os.O_RDWR | os.O_CREAT, 0o600)
    try:
        fcntl.flock(handle, fcntl.LOCK_EX | (0 if wait else fcntl.LOCK_NB))
    except BlockingIOError:
        os.close(handle)
        return None
    return handle


def read_text(path):
    try:
        with open(path) as file:
            return file.read().strip()
    except OSError:
        return None


# ---------------------------------------------------------------- the profile

def quoted(path):
    return '"' + path.replace("\\", "\\\\").replace('"', '\\"') + '"'


def profile(machine, mark):
    above, current = [], machine
    while current != "/":
        current = os.path.dirname(current)
        above.append(f"(literal {quoted(current)})")
    inside = f"(subpath {quoted(machine)})"
    return f"""(version 1)
(deny default)

(allow process-fork process-exec)
(allow signal (target same-sandbox))
(allow process-info* (target same-sandbox))
(allow sysctl-read)
(allow ipc-posix-sem ipc-posix-shm)
(allow mach-lookup (global-name "com.apple.system.opendirectoryd.libinfo")
                   (global-name "com.apple.system.notification_center")
                   (global-name "com.apple.system.logger"))

; what macOS itself is made of: none of it is the person's
(allow file-read*
  (literal "/") (literal "/etc") (literal "/tmp") (literal "/var")
  (subpath "/bin") (subpath "/sbin") (subpath "/usr") (subpath "/System") (subpath "/Library")
  (subpath "/private/etc") (subpath "/private/var/db") (subpath "/private/var/select") (subpath "/dev"))
(allow file-read-metadata {" ".join(above)})
(allow file-write* (literal "/dev/null") (literal "/dev/zero") (literal "/dev/dtracehelper"))
(allow file-read* file-write* (literal "/dev/tty"))
(allow file-ioctl (literal "/dev/dtracehelper") (literal "/dev/tty"))

; terminals: only those that a program of this machine made itself
(allow pseudo-tty)
(allow file-read* file-write* file-ioctl (literal "/dev/ptmx"))
(allow file-read* file-write* (require-all (regex #"^/dev/ttys[0-9]+") (extension "com.apple.sandbox.pty")))
(allow file-ioctl (regex #"^/dev/ttys[0-9]+"))

; the machine
(allow file-read* file-write* file-ioctl (regex #"^/private/tmp/everytest-sessions-[0-9]+"))
(allow network* (local unix-socket (regex #"^/private/tmp/everytest-sessions-")) (remote unix-socket (regex #"^/private/tmp/everytest-sessions-")))
(allow file-read* file-write* file-ioctl file-map-executable {inside})
; says which processes are this machine's; there is no such service
(allow mach-lookup (global-name {quoted(mark)}))

; 127.0.0.1 (the sandbox can only say "localhost") and the machine's own sockets
(allow system-socket)
(allow network-bind (local ip "localhost:*") {inside})
(allow network-inbound (local ip "localhost:*") {inside})
(allow network-outbound (remote ip "localhost:*") (remote unix-socket {inside}))
"""


# ---------------------------------------------------------------- the watchdog

def watch(machine, mark):
    for number in (signal.SIGINT, signal.SIGTERM, signal.SIGHUP):
        signal.signal(number, signal.SIG_IGN)
    sys.stdin.buffer.read()  # returns when the plugin closes the pipe, or is gone
    if end_processes(mark):
        remove(machine)


# ---------------------------------------------------------------- the plugin

output = threading.Lock()


def send(message):
    with output:
        try:
            sys.stdout.write(json.dumps(message) + "\n")
            sys.stdout.flush()
        except (OSError, ValueError):
            pass


class Session:
    def __init__(self, number, folder, origin):
        self.number, self.folder, self.origin = number, folder, origin
        self.machine = self.mark = self.slot = self.watchdog = self.program = None
        self.closed = False
        self.writes = queue.Queue()
        self.lock = threading.Lock()

    # -- the machine

    def take_slot(self):
        """A machine is at <folder>/slots/<n>. A kept one asks for the n it was made in, as programs
        have to find their home under the same path; two at once cannot both have it."""
        slots = os.path.join(self.folder, "slots")
        wanted = read_text(os.path.join(self.folder, "kept", self.origin, "slot")) if self.origin else None
        for number in ([int(wanted)] if wanted else []) + list(range(1, 1000)):
            handle = locked(os.path.join(slots, f"{number}.lock"), wait=False)
            if handle is not None:
                return number, handle
        raise Refused("too many machines at once in " + self.folder, "internal")

    def start_machine(self):
        for name in ("slots", "kept", "marks"):
            os.makedirs(os.path.join(self.folder, name), exist_ok=True)
        number, self.slot = self.take_slot()
        self.machine = os.path.join(self.folder, "slots", str(number))
        # Whoever had this slot is gone, as the lock was free: clear what a killed watchdog left.
        marks = os.path.join(self.folder, "marks")
        old = read_text(os.path.join(marks, f"{number}.current"))
        if old:
            end_processes(f"everytest-seatbelt.{old}")
        remove(self.machine)
        name = uuid.uuid4().hex
        self.mark = f"everytest-seatbelt.{name}"
        with open(os.path.join(marks, f"{number}.current"), "w") as file:
            file.write(name)
        self.watchdog = subprocess.Popen(
            [sys.executable, "-I", os.path.realpath(__file__), "--watch", self.machine, self.mark],
            stdin=subprocess.PIPE, stdout=subprocess.DEVNULL, pass_fds=[self.slot], start_new_session=True)
        if self.origin:
            kept = os.path.join(self.folder, "kept", self.origin)
            guard = locked(os.path.join(self.folder, "kept.lock"), wait=True)
            try:
                if not os.path.isdir(kept):
                    raise Refused(f"there is no kept machine {self.origin}")
                os.utime(kept)
                copy_tree(os.path.join(kept, "files"), self.machine)
            finally:
                os.close(guard)
        for name in ("home", "tmp"):
            os.makedirs(os.path.join(self.machine, name), exist_ok=True)
        log(f"machine {self.machine}" + (f", from {self.origin}" if self.origin else ", new"))

    def end_machine(self, wait=4.5):
        watchdog, self.watchdog = self.watchdog, None
        if watchdog:
            watchdog.stdin.close()
            try:
                watchdog.wait(wait)
            except subprocess.TimeoutExpired:
                log(f"still removing {self.machine}")
        if self.slot is not None:
            os.close(self.slot)  # the watchdog holds the lock until it has removed everything
            self.slot = None

    # -- the program

    def start(self, command):
        with self.lock:
            if self.closed:
                raise Refused("the session is closed", "closed")
            if self.program:
                raise Refused("this session has a program already")
            if not self.machine:
                self.start_machine()
            home = os.path.join(self.machine, "home")
            user = os.environ.get("USER", "user")
            env = {"HOME": home, "TMPDIR": os.path.join(self.machine, "tmp"), "USER": user, "LOGNAME": user,
                   "PATH": "/usr/bin:/bin:/usr/sbin:/sbin", "SHELL": "/bin/sh", "LANG": "en_US.UTF-8"}
            self.program = subprocess.Popen(
                [SANDBOX_EXEC, "-p", profile(self.machine, self.mark), "/bin/sh", "-c", command],
                cwd=home, env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                start_new_session=True, bufsize=0)
        readers = [threading.Thread(target=self.read, args=(self.program.stdout, "data"), daemon=True),
                   threading.Thread(target=self.read, args=(self.program.stderr, "said"), daemon=True)]
        for thread in readers:
            thread.start()
        threading.Thread(target=self.wait, args=(self.program, readers), daemon=True).start()
        threading.Thread(target=self.write_all, daemon=True).start()

    def event(self, name, data):
        with self.lock:
            if not self.closed:
                send({"event": name, "session": self.number, "data": data})

    def read(self, pipe, name):
        while True:
            try:
                piece = os.read(pipe.fileno(), 65536)
            except (OSError, ValueError):
                return
            if not piece:
                return
            if name == "data":
                self.event("data", {"data": base64.b64encode(piece).decode()})
            else:
                self.event("said", {"text": piece.decode(errors="replace")})

    def wait(self, program, readers):
        code = program.wait()
        end = time.monotonic() + 1  # something it started may still hold stdout
        for thread in readers:
            thread.join(max(0, end - time.monotonic()))
        self.event("ended", {"code": 128 - code if code < 0 else code})

    def write_all(self):
        while True:
            request = self.writes.get()
            if request is None:
                return
            number, data = request
            try:
                view = memoryview(data)
                while view:
                    view = view[self.program.stdin.write(view):]
                send({"id": number, "result": None})
            except (OSError, ValueError):
                send({"id": number, "error": {"code": "closed", "message": "the program takes no more input"}})

    # -- keep and close

    def keep(self, name):
        if not re.fullmatch(r"[A-Za-z0-9_][A-Za-z0-9._-]*", name or ""):
            raise Refused(f"{name!r} cannot be the name of a kept machine")
        with self.lock:
            if not self.machine or not self.watchdog:
                raise Refused("there is no machine to keep: nothing was started")
        if not end_processes(self.mark):
            raise Refused("programs of the machine do not end, so it was not kept", "internal")
        kept = os.path.join(self.folder, "kept")
        part = os.path.join(kept, f".part-{uuid.uuid4().hex}")
        try:
            copy_tree(self.machine, os.path.join(part, "files"))
            with open(os.path.join(part, "slot"), "w") as file:
                file.write(os.path.basename(self.machine))
            guard = locked(os.path.join(self.folder, "kept.lock"), wait=True)
            try:
                target = os.path.join(kept, name)
                old = os.path.join(kept, f".old-{uuid.uuid4().hex}")
                if os.path.isdir(target):
                    os.rename(target, old)
                os.rename(part, target)
                remove(old)
            finally:
                os.close(guard)
        finally:
            remove(part)
        self.end_machine()

    def close(self):
        with self.lock:
            self.closed = True
        self.writes.put(None)
        with self.lock:
            program = self.program
        self.end_machine()
        if program:
            try:
                program.kill()
                program.wait(1)
            except (OSError, subprocess.TimeoutExpired):
                pass


def forget_old(folder):
    """Kept machines that nothing began from for some days."""
    kept = os.path.join(folder, "kept")
    if not os.path.isdir(kept):
        return
    guard = locked(os.path.join(folder, "kept.lock"), wait=True)
    try:
        for name in os.listdir(kept):
            path = os.path.join(kept, name)
            if time.time() - os.lstat(path).st_mtime > DAYS_KEPT * 86400:
                remove(path)
    finally:
        os.close(guard)


def can_start():
    if sys.platform != "darwin" or not os.access(SANDBOX_EXEC, os.X_OK):
        raise Refused("seatbelt machines need macOS and its sandbox-exec")
    tried = subprocess.run([SANDBOX_EXEC, "-p", "(version 1)(allow default)", "/usr/bin/true"],
                           capture_output=True, text=True)
    if tried.returncode:
        raise Refused("sandbox-exec cannot start here (already in a sandbox?): " + tried.stderr.strip())


sessions, numbers = {}, iter(range(1, 10**9))


def answer(request):
    method, params = request.get("method"), request.get("params") or {}
    if method == "hello":
        return {"name": "seatbelt", "version": "1.0.0", "protocol": 1, "kinds": ["connection", "sandbox"],
                "about": "a folder on this Mac, walled in by sandbox-exec: only 127.0.0.1", "options": OPTIONS}
    if method == "open":
        options = params.get("options") or {}
        known = [option["name"] for option in OPTIONS]
        for name, value in options.items():
            if name not in known:
                raise Refused(f"seatbelt has no option or limit {name}; it has {', '.join(known)}")
            if not isinstance(value, str) or not value:
                raise Refused(f"the option {name} has to be a text")
        folder = os.path.expanduser(options.get("folder", "~/.cache/everytest-seatbelt"))
        folder = os.path.realpath(os.path.join(params.get("directory") or os.getcwd(), folder))
        origin = options.get("from")
        if origin:
            if not re.fullmatch(r"[A-Za-z0-9_][A-Za-z0-9._-]*", origin):
                raise Refused(f"there is no kept machine {origin}")
        forget_old(folder)
        if origin and not os.path.isdir(os.path.join(folder, "kept", origin)):
            raise Refused(f"there is no kept machine {origin}")
        number = next(numbers)
        sessions[number] = Session(number, folder, origin)
        return number
    if method == "close":
        session = sessions.pop(request.get("session"), None)
        if session:
            session.close()
        return None
    if method == "call":
        action = request.get("action")
        if action == "check":
            return can_start()
        if action not in ("start", "write", "keep"):
            raise Refused(f"seatbelt has no action {action}", "unsupported")
        session = sessions.get(request.get("session"))
        if not session:
            raise Refused("the session is closed", "closed")
        if action == "start":
            return session.start(params["command"])
        if action == "keep":
            return session.keep(params.get("name"))
        if not session.program:
            raise Refused("no program was started", "closed")
        session.writes.put((request["id"], base64.b64decode(params["data"])))
        return LATER
    return None


LATER = object()


def handle(request):
    try:
        result = answer(request)
    except Refused as error:
        send({"id": request["id"], "error": {"code": error.code, "message": str(error)}})
    except Exception as error:
        send({"id": request["id"], "error": {"code": "internal", "message": f"{type(error).__name__}: {error}"}})
    else:
        if result is not LATER:
            send({"id": request["id"], "result": result})


def main():
    working = []
    for line in sys.stdin:
        request = json.loads(line)
        if request.get("method") == "shutdown":
            break
        # write only queues, so it stays in order; all else may take long and gets a thread
        if request.get("action") == "write" or request.get("method") in ("hello", "open"):
            handle(request)
        else:
            thread = threading.Thread(target=handle, args=(request,))
            thread.start()
            working = [t for t in working if t.is_alive()] + [thread]
    for thread in working:
        thread.join(5)
    for session in list(sessions.values()):
        session.close()


if __name__ == "__main__":
    if sys.argv[1:2] == ["--watch"]:
        watch(*sys.argv[2:4])
    else:
        main()
