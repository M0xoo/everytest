#!/usr/bin/env python3
"""EveryTest connection plugin: goes straight to the machine that a server gave a run."""
import base64, hashlib, http.client, json, os, queue, socket, ssl, struct, sys, threading, time
from urllib.parse import quote, urlsplit

out_lock = threading.Lock()


def send(message):
    with out_lock:
        sys.stdout.write(json.dumps(message) + "\n")
        sys.stdout.flush()


def trace(text):
    """With STRAIGHT_TRACE=1, say on stderr what goes on. Never the key."""
    if os.environ.get("STRAIGHT_TRACE"):
        sys.stderr.write(f"straight: {text}\n")
        sys.stderr.flush()


def answer(request, result=None):
    send({"id": request["id"], "result": result})


def fail(request, code, message):
    send({"id": request["id"], "error": {"code": code, "message": message}})


class Refused(Exception):
    def __init__(self, code, message):
        super().__init__(message)
        self.code = code


class Lost(Exception):
    pass


class WebSocket:
    def __init__(self, url, headers):
        parts = urlsplit(url)
        secure = parts.scheme in ("https", "wss")
        port = parts.port or (443 if secure else 80)
        sock = socket.create_connection((parts.hostname, port), timeout=15)
        if secure:
            sock = ssl.create_default_context().wrap_socket(sock, server_hostname=parts.hostname)
        self.sock = sock
        self.lock = threading.Lock()
        path = (parts.path or "/") + ("?" + parts.query if parts.query else "")
        nonce = base64.b64encode(os.urandom(16)).decode()
        lines = [f"GET {path} HTTP/1.1"]
        given = {name.lower() for name in headers}
        if "host" not in given:
            lines.append(f"Host: {parts.netloc.rsplit('@', 1)[-1]}")
        lines += ["Upgrade: websocket", "Connection: Upgrade", f"Sec-WebSocket-Key: {nonce}",
                  "Sec-WebSocket-Version: 13"]
        lines += [f"{name}: {value}" for name, value in headers.items()]
        sock.sendall(("\r\n".join(lines) + "\r\n\r\n").encode())
        self.file = sock.makefile("rb")
        status = self.file.readline().decode("latin-1").split()
        reply = {}
        while True:
            line = self.file.readline().decode("latin-1").strip()
            if not line:
                break
            name, _, value = line.partition(":")
            reply[name.lower()] = value.strip()
        accept = base64.b64encode(hashlib.sha1(
            (nonce + "258EAFA5-E914-47DA-95CA-C5AB0DC85B11").encode()).digest()).decode()
        if len(status) < 2 or status[1] != "101" or reply.get("sec-websocket-accept") != accept:
            raise Lost("the machine refused the connection" + (f" ({status[1]})" if len(status) > 1 else ""))

    def send(self, opcode, payload):
        size = len(payload)
        head = bytes([0x80 | opcode])
        if size < 126:
            head += bytes([0x80 | size])
        elif size < 65536:
            head += bytes([0x80 | 126]) + struct.pack(">H", size)
        else:
            head += bytes([0x80 | 127]) + struct.pack(">Q", size)
        mask = os.urandom(4)
        if size:
            key = (mask * (size // 4 + 1))[:size]
            payload = (int.from_bytes(payload, "big") ^ int.from_bytes(key, "big")).to_bytes(size, "big")
        with self.lock:
            self.sock.sendall(head + mask + payload)

    def read(self, size):
        data = self.file.read(size)
        if len(data) < size:
            raise Lost("the connection to the machine closed")
        return data

    def message(self):
        """The next whole message as (opcode, bytes). Answers pings."""
        kind, whole = None, b""
        while True:
            first, second = self.read(2)
            opcode, size = first & 0x0F, second & 0x7F
            if size == 126:
                size = struct.unpack(">H", self.read(2))[0]
            elif size == 127:
                size = struct.unpack(">Q", self.read(8))[0]
            mask = self.read(4) if second & 0x80 else None
            payload = self.read(size)
            if mask:
                payload = bytes(b ^ mask[i % 4] for i, b in enumerate(payload))
            if opcode == 8:
                raise Lost("the machine closed the connection")
            if opcode == 9:
                self.send(10, payload)
                continue
            if opcode == 10:
                continue
            if opcode:
                kind = opcode
            whole += payload
            if first & 0x80:
                return kind, whole

    def close(self):
        try:
            self.send(8, struct.pack(">H", 1000))
        except OSError:
            pass
        try:
            self.sock.shutdown(socket.SHUT_RDWR)
        except OSError:
            pass


def ask_reach(options, closed, say):
    """Ask the server where the machine is, until it is on."""
    parts = urlsplit(options["server"])
    make = http.client.HTTPSConnection if parts.scheme == "https" else http.client.HTTPConnection
    path = parts.path.rstrip("/") + f"/v1/runs/{quote(str(options['run']), safe='')}/reach"
    began = time.monotonic()
    said = began
    while not closed.is_set():
        connection = make(parts.hostname, parts.port, timeout=15)
        try:
            connection.request("POST", path, headers={"Authorization": f"Bearer {options['key']}",
                                                      "Content-Length": "0"})
            response = connection.getresponse()
            status, body = response.status, response.read()
        except (OSError, http.client.HTTPException) as error:
            raise Lost(f"the server at {options['server']} cannot be reached: {error}")
        finally:
            connection.close()
        try:
            reply = json.loads(body)
        except ValueError:
            reply = {}
        if status != 200:
            why = f"the server answered {status}: {reply.get('error', 'no reason given')}"
            if 400 <= status < 500 and status != 429:
                raise Refused("invalid", why)
            raise Lost(why)
        if reply.get("is_on"):
            reach = reply.get("reach")
            if not reach:
                raise Refused("invalid", "only the server can reach this machine: remove `connection` "
                                         "from machines.yml and use the plugin `cloud`")
            return reach
        now = time.monotonic()
        if now - said >= 10:
            said = now
            say(f"waiting for the machine, {int(now - began)} seconds\n")
        closed.wait(0.5)
    return None


class Session:
    def __init__(self, number, options):
        self.number = number
        self.options = options
        self.closed = threading.Event()
        self.socket = None
        self.started = False
        self.writes = queue.Queue()
        self.guard = threading.Lock()

    def event(self, name, data):
        # Nothing may follow `close`, so check and send under one lock.
        with self.guard:
            if not self.closed.is_set():
                send({"event": name, "session": self.number, "data": data})

    def say(self, text):
        self.event("said", {"text": text})

    def start(self, command):
        threading.Thread(target=self.run, args=(command,), daemon=True).start()

    def run(self, command):
        try:
            reach = ask_reach(self.options, self.closed, self.say)
            if reach is None:
                return
            ws = WebSocket(reach["url"], reach.get("headers") or {})
            with self.guard:
                self.socket = ws
                if self.closed.is_set():
                    ws.close()
                    return
            ws.send(1, json.dumps({"command": command}).encode())
            trace(f"session {self.number} of run {self.options['run']} connected to {urlsplit(reach['url']).netloc}")
            threading.Thread(target=self.write_on, daemon=True).start()
            ws.sock.settimeout(15)
            while True:
                kind, payload = ws.message()
                if kind == 2:
                    if payload:
                        self.event("data", {"data": base64.b64encode(payload).decode()})
                    continue
                text = json.loads(payload)
                if "said" in text:
                    self.say(text["said"])
                if "ended" in text:
                    trace(f"session {self.number} machine sent ended {json.dumps(text['ended'])}")
                    ended = text["ended"]
                    # A program killed by a signal comes as `"code": null`, without the number.
                    if ended.get("code") is None and "lost" not in ended:
                        ended = {"lost": "the program on the machine was ended by a signal"}
                    self.event("ended", ended)
                    break
        except socket.timeout:
            self.event("ended", {"lost": "nothing came from the machine for 15 seconds"})
        except (Lost, Refused) as error:
            self.event("ended", {"lost": str(error)})
        except (OSError, ValueError, KeyError) as error:
            self.event("ended", {"lost": f"the connection to the machine broke: {error}"})
        finally:
            if self.socket:
                self.socket.close()

    def write_on(self):
        while True:
            item = self.writes.get()
            if item is None:
                return
            request, data = item
            try:
                if self.closed.is_set():
                    raise OSError
                self.socket.send(2, data)
                answer(request)
            except OSError:
                fail(request, "closed", "the connection to the machine is over")

    def close(self):
        with self.guard:
            self.closed.set()
            ws = self.socket
        self.writes.put(None)
        if ws:
            ws.close()


OPTIONS = [
    {"name": "server", "description": "The address of the server"},
    {"name": "run", "description": "The id of the run"},
    {"name": "key", "description": "What lets this run in"},
]


def main():
    sessions, number = {}, 0
    for line in sys.stdin:
        request = json.loads(line)
        method = request.get("method")
        if method in ("hello", "open", "close", "shutdown"):
            trace(method + (f" options {sorted(request['params'].get('options') or {})}" if method == "open" else ""))
        if method == "hello":
            answer(request, {"name": "straight", "version": "1.0.0", "protocol": 1,
                             "kinds": ["connection"], "options": OPTIONS})
        elif method == "open":
            options = request["params"].get("options") or {}
            missing = [o["name"] for o in OPTIONS if not options.get(o["name"])]
            if missing:
                fail(request, "invalid", f"missing {', '.join(missing)}: a server gives these, "
                                         "so use this connection with `--on everytest`")
                continue
            number += 1
            sessions[number] = Session(number, options)
            answer(request, number)
        elif method == "call":
            session = sessions.get(request.get("session"))
            action = request.get("action")
            if session is None:
                fail(request, "closed", "the session is over")
            elif action == "start" and not session.started:
                session.started = True
                session.start(request["params"]["command"])
                answer(request)
            elif action == "write" and session.started:
                session.writes.put((request, base64.b64decode(request["params"]["data"])))
            else:
                fail(request, "unsupported", f"there is no action {action} here")
        elif method == "close":
            session = sessions.pop(request.get("session"), None)
            if session:
                session.close()
            answer(request)
        elif method == "shutdown":
            break
        else:
            answer(request)
    for session in sessions.values():
        session.close()


if __name__ == "__main__":
    main()
