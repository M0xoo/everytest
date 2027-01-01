#!/usr/bin/env python3
"""The agent plugin `mender` for `everytest fix`."""
import json, os, shlex, signal, subprocess, sys, tempfile, threading

OPTIONS = [{"name": "run", "description": "The command that starts mender"}]
ACTIONS = [{"name": "work", "kind": "act", "description": "Does a task in a folder"}]
DEFAULT = [sys.executable, os.path.join(os.path.dirname(os.path.realpath(__file__)), os.pardir, "mender.py")]

sessions = {}  # number -> {"command": [...], "child": Popen or None, "closed": bool}
lock = threading.Lock()  # for stdout and for the children
workers = []


def send(message):
    with lock:
        print(json.dumps(message), flush=True)


def fail(request, code, text):
    send({"id": request["id"], "error": {"code": code, "message": " ".join(text.split())}})


def end(child):
    """End mender and all that it started."""
    try:
        os.killpg(child.pid, signal.SIGKILL)
    except (ProcessLookupError, PermissionError):
        pass


def work(request, number, session):
    params = request["params"]
    try:
        # Files, not pipes, for what is not read line by line: nothing can block.
        with tempfile.TemporaryFile("w+") as task, tempfile.TemporaryFile("w+") as errors:
            task.write(params["task"])
            task.seek(0)
            with lock:
                if session["closed"]:
                    raise RuntimeError("closed before mender started")
                child = session["child"] = subprocess.Popen(
                    session["command"], cwd=params["folder"], stdin=task, stdout=subprocess.PIPE,
                    stderr=errors, text=True, errors="replace", start_new_session=True)
            said = ""
            for line in child.stdout:
                line = line.strip()
                if line:
                    said = line
                    send({"session": number, "event": "step", "data": {"text": line}})
            status = child.wait()
            end(child)  # whatever it left behind
            errors.seek(0)
            why = errors.read().strip().splitlines()
        if session["closed"]:
            fail(request, "closed", "mender was ended before it had finished")
        elif status != 0:
            fail(request, "internal", f"mender ended with {status}: {why[-1] if why else 'it said nothing'}")
        else:
            send({"id": request["id"], "result": {"said": said, "tokens": 0, "cost": 0}})
    except OSError as error:
        fail(request, "invalid", f"could not start mender: {error}")
    except Exception as error:
        fail(request, "internal", str(error))


def close(number):
    session = sessions.pop(number, None)
    if session:
        with lock:
            session["closed"] = True
            if session["child"]:
                end(session["child"])


def handle(request):
    method, params = request.get("method"), request.get("params") or {}
    if method == "hello":
        result = {"name": "mender", "version": "1.0.0", "protocol": 1, "kinds": ["agent"],
                  "options": OPTIONS, "actions": ACTIONS}
    elif method == "open":
        options = params.get("options") or {}
        unknown = [name for name in options if name != "run"]
        if unknown:
            return fail(request, "invalid", f"unknown option {unknown[0]}: there is only `run`")
        run = options.get("run")
        if run is not None and (not isinstance(run, str) or not run.strip()):
            return fail(request, "invalid", "`run` has to be a command")
        number = request["id"]
        sessions[number] = {"command": shlex.split(run) if run else DEFAULT, "child": None, "closed": False}
        result = number
    elif method == "call":
        if request.get("action") != "work":
            return fail(request, "unsupported", f"mender has no action {request.get('action')}")
        number = request.get("session")
        if number not in sessions:
            return fail(request, "closed", "the session is gone")
        worker = threading.Thread(target=work, args=(request, number, sessions[number]))
        workers.append(worker)
        return worker.start()
    elif method == "close":
        close(request.get("session"))
        result = None
    else:
        result = None
    send({"id": request["id"], "result": result})


def stop(*_):
    for number in list(sessions):
        close(number)
    for worker in workers:
        worker.join(5)


signal.signal(signal.SIGTERM, lambda *_: sys.exit(1))
try:
    for line in sys.stdin:
        handle(json.loads(line))
finally:
    stop()
