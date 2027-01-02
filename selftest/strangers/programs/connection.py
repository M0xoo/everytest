#!/usr/bin/env python3
"""EveryTest connection plugin: reaches server.py over a socket on this computer."""
import base64, json, os, socket, sys, threading

OPTIONS = [{"name": "port", "description": "The port that server.py listens on, on 127.0.0.1"},
           {"name": "key", "description": "The key file that server.py wrote"}]
out_lock = threading.RLock()
sessions = {}


def out(message):
    with out_lock:
        sys.stdout.write(json.dumps(message) + "\n")
        sys.stdout.flush()


class Error(Exception):
    def __init__(self, code, message):
        self.code, self.message = code, message


def fail(ident, code, message):
    out({"id": ident, "error": {"code": code, "message": message}})


class Session:
    def __init__(self, number, port, key):
        self.number, self.port, self.key = number, port, key
        self.sock, self.writing, self.closed = None, None, False

    def event(self, name, data):
        with out_lock:
            if not self.closed:
                out({"event": name, "session": self.number, "data": data})

    def start(self, command):
        try:
            self.sock = socket.create_connection(("127.0.0.1", self.port), 5)
            self.sock.settimeout(None)
            self.sock.sendall((json.dumps({"key": self.key, "start": command}) + "\n").encode())
        except OSError as error:
            self.event("ended", {"lost": f"no server on 127.0.0.1:{self.port} ({error}): start server.py"})
            return
        threading.Thread(target=self.read, daemon=True).start()

    def read(self):
        end = None
        try:
            for line in self.sock.makefile("rb"):
                m = json.loads(line)
                if "data" in m:
                    self.event("data", {"data": m["data"]})
                elif "said" in m:
                    self.event("said", {"text": base64.b64decode(m["said"]).decode(errors="replace")})
                elif "wrote" in m:
                    self.wrote(m["wrote"])
                else:
                    end = m
                    self.event("ended", m)
        except (OSError, ValueError):
            pass
        if end is None:
            self.event("ended", {"lost": "the connection to server.py broke"})
        self.wrote(False)

    def wrote(self, ok):
        with out_lock:
            ident, self.writing = self.writing, None
        if ident is None:
            return
        if ok:
            out({"id": ident, "result": None})
        else:
            fail(ident, "closed", "the program takes no more input")

    def write(self, ident, data):
        if not self.sock:
            raise Error("closed", "the program was not started")
        self.writing = ident
        try:
            self.sock.sendall((json.dumps({"write": data}) + "\n").encode())
        except OSError:
            self.wrote(False)

    def close(self):
        with out_lock:
            self.closed = True
        if self.sock:
            try:
                self.sock.shutdown(socket.SHUT_RDWR)
            except OSError:
                pass
        self.wrote(False)


def open_session(params, number):
    options = params.get("options") or {}
    try:
        port = int(options["port"])
        path = os.path.join(params["directory"], str(options["key"]))
    except (KeyError, ValueError):
        raise Error("invalid", "set port (a number) and key (the key file of server.py)")
    try:
        with open(path) as f:
            key = f.read().strip()
    except OSError:
        # The server may only be starting: not `invalid`, so EveryTest may try again.
        raise Error("closed", f"cannot read the key file {path}: start server.py")
    sessions[number] = Session(number, port, key)


last = 0
for line in sys.stdin:
    request = json.loads(line)
    ident, method, params = request.get("id"), request.get("method"), request.get("params") or {}
    try:
        if method == "hello":
            result = {"name": "folder", "version": "1.0.0", "protocol": 1,
                      "kinds": ["connection"], "options": OPTIONS}
        elif method == "open":
            open_session(params, last + 1)
            last += 1
            result = last
        elif method == "call":
            action = request.get("action")
            if action not in ("start", "write"):
                raise Error("unsupported", f"no action {action}")
            current = sessions.get(request.get("session"))
            if not current:
                raise Error("closed", "the session is over")
            if action == "write":
                current.write(ident, params["data"])
                continue
            current.start(params["command"])
            result = None
        elif method == "close":
            current = sessions.pop(request.get("session"), None)
            if current:
                current.close()
            result = None
        elif method == "shutdown":
            break
        else:
            result = None
        out({"id": ident, "result": result})
    except Error as error:
        fail(ident, error.code, error.message)
    except Exception as error:
        fail(ident, "internal", f"{type(error).__name__}: {error}")
for current in list(sessions.values()):
    current.close()
