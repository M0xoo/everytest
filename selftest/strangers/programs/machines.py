#!/usr/bin/env python3
"""EveryTest plugin: machines of a server, and the way to them, both from the rack."""
import json
import os
import platform
import socket
import sys
import threading

OPTIONS = [
    {"name": "socket", "description": "Where the rack listens"},
    {"name": "machine", "description": "The machine to connect to, which the server fills in"},
]
PROCESSORS = os.cpu_count() or 1
MEMORY = os.sysconf("SC_PAGE_SIZE") * os.sysconf("SC_PHYS_PAGES") // 2**30
SYSTEM = {"Darwin": "mac", "Linux": "linux"}.get(platform.system(), "windows")
ARCHITECTURES = ({"arm64", "aarch64"} if platform.machine() in ("arm64", "aarch64") else {"x86_64", "x64", "amd64"})

printing = threading.Lock()
sessions = {}   # number -> {"socket": path} or a Link
# The server opens the way to a machine with `machine` alone, without the options
# of server.yml. So the last socket named is kept, and else it is next to this file.
known = {"socket": os.path.join(os.path.dirname(os.path.abspath(__file__)), "rack.sock")}


class Failure(Exception):
    def __init__(self, code, message):
        super().__init__(message)
        self.code = code


def out(message):
    with printing:
        print(json.dumps(message), flush=True)


def connect(path):
    line = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
    try:
        line.connect(path)
    except OSError as error:
        line.close()
        raise Failure("internal", f"the rack does not answer at {path} ({error.strerror or error}); start rack.py") from None
    return line


def ask(path, **request):
    with connect(path) as line, line.makefile("rw") as file:
        file.write(json.dumps(request) + "\n")
        file.flush()
        answer = file.readline()
    if not answer:
        raise Failure("internal", "the rack hung up without an answer")
    return json.loads(answer)


class Link:
    """A session on a machine: one program there, over one connection to the rack."""

    def __init__(self, number, path, machine):
        self.number, self.path, self.machine = number, path, machine
        self.line = None
        self.closed = False
        self.waiting = []   # ids of write requests
        self.sending = threading.Lock()

    def event(self, name, data):
        if not self.closed:
            out({"event": name, "session": self.number, "data": data})

    def start(self, command):
        self.line = connect(self.path)
        self.file = self.line.makefile("rb")
        self.say(op="run", name=self.machine, command=command)
        answer = json.loads(self.file.readline() or b'{"gone": "the rack hung up"}')
        if "gone" in answer:
            raise Failure("invalid", answer["gone"])
        threading.Thread(target=self.listen, daemon=True).start()

    def say(self, **message):
        with self.sending:
            self.line.sendall((json.dumps(message) + "\n").encode())

    def listen(self):
        ended = False
        try:
            for text in self.file:
                message = json.loads(text)
                if "out" in message:
                    self.event("data", {"data": message["out"]})
                elif "err" in message:
                    import base64
                    self.event("said", {"text": base64.b64decode(message["err"]).decode(errors="replace")})
                elif "wrote" in message and self.waiting:
                    out({"id": self.waiting.pop(0), "result": None})
                elif "ended" in message:
                    ended = True
                    self.event("ended", {"code": message["ended"]})
        except (OSError, ValueError):
            pass
        if not ended:
            self.event("ended", {"lost": f"the machine {self.machine} is gone"})
        while self.waiting:
            out({"id": self.waiting.pop(0), "error": {"code": "closed", "message": "the connection is over"}})

    def write(self, request_id, data):
        if self.line is None:
            raise Failure("closed", "nothing was started")
        self.waiting.append(request_id)
        try:
            self.say(write=data)
        except OSError:
            self.waiting.remove(request_id)
            raise Failure("closed", "the connection is over") from None

    def close(self):
        self.closed = True
        if self.line is not None:
            try:
                self.line.shutdown(socket.SHUT_RDWR)
            except OSError:
                pass
            self.line.close()


def wishes(wants):
    """The labels a run wishes for; refuses every wish that cannot be met."""
    def refuse(text):
        raise Failure("invalid", f"the rack {text}")

    for name, value in wants.items():
        if value is None or value == []:
            continue
        if name == "system":
            if value != SYSTEM:
                refuse(f"has only {SYSTEM} machines, not {value}")
        elif name == "processor":
            if value not in ARCHITECTURES:
                refuse(f"has no {value} processor")
        elif name == "memory":
            if not isinstance(value, (int, float)) or value > MEMORY:
                refuse(f"has no machine with {value} GB of memory, only {MEMORY}")
        elif name == "region":
            refuse(f"has no regions, so not {value}")
        elif name == "labels":
            unknown = [label for label in value if label != "big"]
            if unknown:
                refuse(f"knows no label {unknown[0]}, only big")
        else:
            refuse(f"does not know the wish {name}")
    return wants.get("labels") or []


def place(path, action, params):
    if action == "offer":
        return {"processors": PROCESSORS, "memory": MEMORY, "start": 0, "minute": 0, "least": 0}
    if action == "start":
        labels = wishes(params.get("wants") or {})
        answer = ask(path, op="start", owner=params["owner"], name=params["name"],
                     seconds=params["seconds"], labels=labels)
        return {"is_on": answer["on"]}
    if action == "stop":
        ask(path, op="stop", owner=params["owner"], name=params["name"])
        return {"cost": 0}
    if action == "list":
        return ask(path, op="list", owner=params["owner"])["names"]
    raise Failure("unsupported", f"unsupported action {action}")


def answer(request):
    """The result of a request, or ... when it is answered later."""
    method, params = request.get("method"), request.get("params") or {}
    if method == "hello":
        return {"name": "rack", "version": "1.0.0", "protocol": 1,
                "kinds": ["machines", "connection"], "options": OPTIONS}
    if method == "open":
        options = params.get("options") or {}
        unknown = sorted(set(options) - {"socket", "machine"})
        if unknown:
            raise Failure("invalid", f"there is no option {unknown[0]}; there are socket and machine")
        number, machine = request["id"], options.get("machine")
        if isinstance(options.get("socket"), str):
            path = known["socket"] = os.path.abspath(os.path.join(params.get("directory") or ".", options["socket"]))
        elif machine is not None:
            path = known["socket"]
        else:
            raise Failure("invalid", "say where the rack listens: socket")
        if machine is None:
            sessions[number] = {"socket": path}
        else:
            if not ask(path, op="find", name=machine)["found"]:
                raise Failure("invalid", f"the machine {machine} is gone")
            sessions[number] = Link(number, path, machine)
        return number
    if method == "close":
        session = sessions.pop(request.get("session"), None)
        if isinstance(session, Link):
            session.close()
    if method == "call":
        session = sessions.get(request.get("session"))
        action = request.get("action")
        if session is None:
            raise Failure("closed", "the session is gone")
        if isinstance(session, dict):
            return place(session["socket"], action, params)
        if action == "start":
            session.start(params["command"])
            return None
        if action == "write":
            session.write(request["id"], params["data"])
            return ...
        raise Failure("unsupported", f"unsupported action {action}")
    return None


def handle(request):
    try:
        result = answer(request)
        if result is not ...:
            out({"id": request["id"], "result": result})
    except Failure as error:
        out({"id": request["id"], "error": {"code": error.code, "message": str(error)}})
    except Exception as error:
        out({"id": request["id"], "error": {"code": "internal", "message": " ".join(repr(error).split())}})


def main():
    for line in sys.stdin:
        request = json.loads(line)
        if request.get("method") == "shutdown":
            break
        # write must reach the rack in order and never blocks for long, so it
        # stays on this thread; everything else must not hold up others.
        if request.get("action") == "write" or request.get("method") in ("hello", "open", "close"):
            handle(request)
        else:
            threading.Thread(target=handle, args=(request,)).start()


if __name__ == "__main__":
    main()
