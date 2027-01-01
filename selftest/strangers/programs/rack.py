#!/usr/bin/env python3
"""A pretend rack: at most three machines, each a folder in which commands run.

It listens on a Unix socket and alone ends a machine whose time is over, whether
or not anybody is connected. One JSON object per line, in both directions.

    python3 rack.py rack.sock rack
"""
import base64
import json
import os
import shutil
import signal
import socket
import socketserver
import subprocess
import sys
import threading
import time

SLOTS = 3          # machines at once
BIG = 1            # of them, how many can be labelled big

SOCKET, ROOT = (os.path.abspath(p) for p in sys.argv[1:3])
STATE = os.path.join(ROOT, "machines.json")
lock = threading.RLock()
machines = {}      # "owner/name" -> {"owner", "name", "slot", "until", "labels"}
groups = {}        # "owner/name" -> process groups of its commands


def log(text):
    print(time.strftime("%H:%M:%S"), text, file=sys.stderr, flush=True)


def save():
    with open(STATE + ".new", "w") as out:
        json.dump(machines, out, indent=1)
    os.replace(STATE + ".new", STATE)


def folder_of(machine):
    return os.path.join(ROOT, f"m{machine['slot']}")


def processes_of(folder):
    """Everything whose command line or environment names the folder of a machine,
    so also what left its process group."""
    listing = subprocess.run(["ps", "-axEwwo", "pid=,command="], capture_output=True, text=True, errors="replace")
    found = []
    for line in listing.stdout.splitlines():
        pid, _, command = line.strip().partition(" ")
        if folder + os.sep in command or f"HOME={folder} " in command + " ":
            found.append(int(pid))
    return [pid for pid in found if pid != os.getpid()]


def end(key, why):
    with lock:
        machine = machines.get(key)
        if machine is None:
            return
        folder = folder_of(machine)
        for group in groups.pop(key, set()):
            try:
                os.killpg(group, signal.SIGKILL)
            except (ProcessLookupError, PermissionError):
                pass
        for pid in processes_of(folder):
            try:
                os.kill(pid, signal.SIGKILL)
            except (ProcessLookupError, PermissionError):
                pass
        shutil.rmtree(folder, ignore_errors=True)
        del machines[key]
        save()
        log(f"ended {key}: {why}")


def watch():
    while True:
        with lock:
            over = [key for key, m in machines.items() if m["until"] <= time.time()]
            for key in over:
                end(key, "its time is over")
        time.sleep(0.5)


def start(owner, name, seconds, labels):
    key = f"{owner}/{name}"
    with lock:
        if key in machines:
            return True
        used = {m["slot"] for m in machines.values()}
        free = [slot for slot in range(1, SLOTS + 1) if slot not in used]
        if not free or ("big" in labels and sum("big" in m["labels"] for m in machines.values()) >= BIG):
            return False
        machine = {"owner": owner, "name": name, "slot": free[0], "until": time.time() + seconds, "labels": labels}
        shutil.rmtree(folder_of(machine), ignore_errors=True)
        os.makedirs(os.path.join(folder_of(machine), "tmp"), mode=0o700)
        machines[key] = machine
        save()
        log(f"started {key} in m{free[0]} for {seconds}s {labels}")
        return True


class Line(socketserver.StreamRequestHandler):
    def send(self, **message):
        with self.writing:
            try:
                self.wfile.write((json.dumps(message) + "\n").encode())
                self.wfile.flush()
            except OSError:
                pass

    def handle(self):
        self.writing = threading.Lock()
        first = self.rfile.readline()
        if not first:
            return
        request = json.loads(first)
        op = request["op"]
        if op == "start":
            self.send(on=start(request["owner"], request["name"], request["seconds"], request["labels"]))
        elif op == "stop":
            end(f"{request['owner']}/{request['name']}", "stopped")
            self.send(stopped=True)
        elif op == "list":
            with lock:
                self.send(names=[m["name"] for m in machines.values() if m["owner"] == request["owner"]])
        elif op == "find":
            with lock:
                self.send(found=any(m["name"] == request["name"] for m in machines.values()))
        elif op == "run":
            self.run(request["name"], request["command"])

    def run(self, name, command):
        """Runs a command on a machine for as long as this connection lasts."""
        with lock:
            key = next((k for k, m in machines.items() if m["name"] == name), None)
            if key is None:
                self.send(gone=f"the machine {name} is gone")
                return
            home = folder_of(machines[key])
            env = {
                "HOME": home,
                "PATH": os.environ.get("PATH", "/usr/bin:/bin"),
                "SHELL": "/bin/sh",
                "LANG": "en_US.UTF-8",
                "TMPDIR": os.path.join(home, "tmp"),
                "XDG_CONFIG_HOME": os.path.join(home, ".config"),
                "XDG_CACHE_HOME": os.path.join(home, ".cache"),
                "XDG_DATA_HOME": os.path.join(home, ".local"),
            }
            process = subprocess.Popen(["/bin/sh", "-c", command], cwd=home, env=env, start_new_session=True,
                                       stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
            groups.setdefault(key, set()).add(process.pid)
        self.send(started=True)

        def pass_on(stream, field):
            while chunk := os.read(stream.fileno(), 65536):
                self.send(**{field: base64.b64encode(chunk).decode()})

        readers = [threading.Thread(target=pass_on, args=(process.stdout, "out"), daemon=True),
                   threading.Thread(target=pass_on, args=(process.stderr, "err"), daemon=True)]
        for reader in readers:
            reader.start()

        def wait():
            code = process.wait()
            deadline = time.time() + 1  # something it started may hold its output open
            for reader in readers:
                reader.join(max(0, deadline - time.time()))
            self.send(ended=code if code >= 0 else 128 - code)

        threading.Thread(target=wait, daemon=True).start()
        try:
            for line in self.rfile:
                try:
                    process.stdin.write(base64.b64decode(json.loads(line)["write"]))
                    process.stdin.flush()
                    self.send(wrote=True)
                except (BrokenPipeError, ValueError, OSError):
                    self.send(wrote=False)
        except OSError:
            pass
        finally:
            # The connection is over, so the command is too. What it detached stays.
            if process.poll() is None:
                try:
                    os.killpg(process.pid, signal.SIGKILL)
                except (ProcessLookupError, PermissionError):
                    pass


class Server(socketserver.ThreadingMixIn, socketserver.UnixStreamServer):
    daemon_threads = True


os.makedirs(ROOT, mode=0o700, exist_ok=True)
if os.path.exists(STATE):
    with open(STATE) as file:
        machines = json.load(file)
if os.path.exists(SOCKET):
    os.remove(SOCKET)
os.umask(0o077)
threading.Thread(target=watch, daemon=True).start()
with Server(SOCKET, Line) as server:
    log(f"rack listening on {SOCKET}")
    server.serve_forever()
