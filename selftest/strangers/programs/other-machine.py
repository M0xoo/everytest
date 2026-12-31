#!/usr/bin/env python3
"""The "other machine": runs commands in a folder of their own, for who has the key."""
import base64, hmac, json, os, queue, secrets, signal, socket, subprocess, sys, threading

port, home, keyfile = int(sys.argv[1]), os.path.abspath(sys.argv[2]), os.path.abspath(sys.argv[3])


def session(conn):
    lines = conn.makefile("rb")
    lock = threading.Lock()

    def send(message):
        with lock:
            try:
                conn.sendall((json.dumps(message) + "\n").encode())
            except OSError:
                pass

    first = json.loads(lines.readline() or b"{}")
    if not hmac.compare_digest(str(first.get("key", "")), key):
        send({"lost": "the key is wrong: give the key file of the running server"})
        conn.close()
        return
    env = {k: os.environ[k] for k in ("PATH", "USER", "LOGNAME", "SHELL", "LANG", "TMPDIR") if k in os.environ}
    env["HOME"] = home
    child = subprocess.Popen(["/bin/sh", "-c", first["start"]], cwd=home, env=env, start_new_session=True,
                             stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE, bufsize=0)

    def pump(pipe, kind):
        while chunk := pipe.read(65536):
            send({kind: base64.b64encode(chunk).decode()})

    pumps = [threading.Thread(target=pump, args=a, daemon=True)
             for a in ((child.stdout, "data"), (child.stderr, "said"))]
    for t in pumps:
        t.start()

    def wait():
        code = child.wait()
        for t in pumps:
            t.join(1)
        send({"code": code if code >= 0 else 128 - code})

    threading.Thread(target=wait, daemon=True).start()
    writes = queue.Queue()

    def writer():
        while (data := writes.get()) is not None:
            try:
                view = memoryview(data)
                while view:
                    view = view[child.stdin.write(view):]
                send({"wrote": True})
            except (OSError, ValueError):
                send({"wrote": False})

    threading.Thread(target=writer, daemon=True).start()
    try:
        for line in lines:
            writes.put(base64.b64decode(json.loads(line)["write"]))
    except OSError:
        pass
    if child.poll() is None:
        try:
            os.killpg(child.pid, signal.SIGKILL)
        except ProcessLookupError:
            pass
    writes.put(None)
    conn.close()


os.makedirs(home, exist_ok=True)
listener = socket.create_server(("127.0.0.1", port))
key = secrets.token_hex(32)
if os.path.exists(keyfile):
    os.remove(keyfile)
with os.fdopen(os.open(keyfile, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600), "w") as f:
    f.write(key)
print("listening", flush=True)
while True:
    threading.Thread(target=session, args=(listener.accept()[0],), daemon=True).start()
