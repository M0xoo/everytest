#!/usr/bin/env python3
"""A storage for `everytest server`: one JSON text file for each entry and each file.

folder/entries/<group>/<name>.json   {"key", "value", "version", "expires"}
folder/files/<path>.json             {"name", "expires", "bytes" (base64)}
folder/last-version                  the highest version ever given
folder/journal                       a write that is under way
folder/lock                          held while a request runs, so that several servers can share
"""
import base64
import contextlib
import fcntl
import hashlib
import json
import os
import sys
import time

ACTIONS = [
    {"name": "read", "kind": "read", "description": "An entry"},
    {"name": "list", "kind": "read", "description": "The entries of a group"},
    {"name": "write", "kind": "act", "description": "Changes entries, all or none"},
    {"name": "keep", "kind": "act", "description": "Keeps a file"},
    {"name": "fetch", "kind": "read", "description": "What is in a file"},
    {"name": "drop", "kind": "act", "description": "Removes files whose names begin alike"},
]
OPTIONS = [{"name": "folder", "description": "Where the text files are"}]
PLAIN = set("abcdefghijklmnopqrstuvwxyz0123456789-_")
sessions = {}


class Invalid(Exception):
    pass


class Unsupported(Exception):
    pass


def safe(part):
    """One part of a name as a file name that cannot leave its folder. Capitals are
    escaped too, as some disks do not tell them apart."""
    text = "".join(c if c in PLAIN else "".join(f"%{b:02x}" for b in c.encode("utf-8", "surrogatepass"))
                   for c in part) or "%"
    if len(text) > 180:
        text = text[:100] + "~" + hashlib.sha256(part.encode("utf-8", "surrogatepass")).hexdigest()
    return text


def path_of(root, kind, name):
    *folders, last = name.split("/")
    return os.path.join(root, kind, *map(safe, folders), safe(last) + ".json")


def sync_folder(folder):
    handle = os.open(folder, os.O_RDONLY)
    try:
        os.fsync(handle)
    finally:
        os.close(handle)


def make_folders(folder):
    if not os.path.isdir(folder):
        make_folders(os.path.dirname(folder))
        with contextlib.suppress(FileExistsError):
            os.mkdir(folder, 0o700)
        sync_folder(os.path.dirname(folder))


def save(path, data):
    """Replaces a file in one step. Only called while the lock is held."""
    folder = os.path.dirname(path)
    make_folders(folder)
    new = path + ".new"
    with open(os.open(new, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600), "w", encoding="utf-8") as out:
        json.dump(data, out, indent=1)
        out.write("\n")
        out.flush()
        os.fsync(out.fileno())
    os.replace(new, path)
    sync_folder(folder)


def remove(path):
    with contextlib.suppress(FileNotFoundError):
        os.remove(path)
        sync_folder(os.path.dirname(path))
        # Folders that hold nothing any more go too. rmdir refuses the others.
        folder = os.path.dirname(path)
        with contextlib.suppress(OSError):
            while os.path.basename(folder) not in ("entries", "files"):
                os.rmdir(folder)
                folder = os.path.dirname(folder)


def load(path):
    try:
        with open(path, encoding="utf-8") as file:
            return json.load(file)
    except FileNotFoundError:
        return None


def alive(record):
    if record is None or (record.get("expires") is not None and record["expires"] <= time.time()):
        return None
    return record


def entry(record):
    return {"key": record["key"], "value": record["value"], "version": record["version"]}


def finish_journal(root):
    """Completes a write that a server began and did not end."""
    journal = os.path.join(root, "journal")
    todo = load(journal)
    if todo is None:
        return
    save(os.path.join(root, "last-version"), todo["last"])
    for change in todo["changes"]:
        path = path_of(root, "entries", change["key"])
        if change["value"] is None:
            remove(path)
        else:
            save(path, change)
    remove(journal)


@contextlib.contextmanager
def locked(root):
    with open(os.path.join(root, "lock"), "a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        finish_journal(root)
        yield


def read(root, params):
    record = alive(load(path_of(root, "entries", params["key"])))
    return record and entry(record)


def list_group(root, params):
    group, after, limit = params["group"], params.get("after"), params["limit"]
    folder = os.path.join(root, "entries", *map(safe, group.split("/")))
    found = []
    with contextlib.suppress(FileNotFoundError):
        for item in os.scandir(folder):
            if item.is_file() and item.name.endswith(".json"):
                record = alive(load(item.path))
                if record:
                    name = record["key"].rsplit("/", 1)[1].encode("utf-8", "surrogatepass")
                    if after is None or name > after.encode("utf-8", "surrogatepass"):
                        found.append((name, entry(record)))
    found.sort(key=lambda pair: pair[0])
    return [record for _, record in found[:limit]]


def write(root, params):
    changes = params["changes"]
    for change in changes:
        record = alive(load(path_of(root, "entries", change["key"])))
        if (record["version"] if record else None) != change["version"]:
            return False
    last = load(os.path.join(root, "last-version")) or 0
    todo = []
    for change in changes:
        last += 1
        todo.append({"key": change["key"], "value": change["value"], "version": last,
                     "expires": change.get("expires")})
    # Once the journal is in place, the write happens, even if this process stops.
    save(os.path.join(root, "journal"), {"last": last, "changes": todo})
    finish_journal(root)
    return True


def keep(root, params):
    base64.b64decode(params["bytes"], validate=True)
    save(path_of(root, "files", params["name"]),
         {"name": params["name"], "expires": params.get("expires"), "bytes": params["bytes"]})


def fetch(root, params):
    record = alive(load(path_of(root, "files", params["name"])))
    return record and record["bytes"]


def drop(root, params):
    for folder, _, names in os.walk(os.path.join(root, "files")):
        for name in names:
            if name.endswith(".json"):
                path = os.path.join(folder, name)
                record = load(path)
                if record and record["name"].startswith(params["prefix"]):
                    remove(path)


CALLS = {"read": read, "list": list_group, "write": write, "keep": keep, "fetch": fetch, "drop": drop}


def answer(request):
    method, params = request.get("method"), request.get("params") or {}
    if method == "hello":
        return {"name": "textfiles", "version": "1.0.0", "protocol": 1, "kinds": ["storage", "files"],
                "options": OPTIONS, "actions": ACTIONS}
    if method == "open":
        options = params.get("options") or {}
        unknown = sorted(set(options) - {"folder"})
        if unknown:
            raise Invalid(f"there is no option {unknown[0]}, only folder")
        folder = options.get("folder")
        if not isinstance(folder, str) or not folder:
            raise Invalid("say where to keep the files: folder")
        root = os.path.abspath(os.path.join(params.get("directory") or ".", folder))
        make_folders(root)
        sessions[request["id"]] = root
        return request["id"]
    if method == "close":
        sessions.pop(request.get("session"), None)
    if method == "call":
        root = sessions.get(request.get("session"))
        if root is None:
            raise Invalid("the session is gone")
        action = CALLS.get(request.get("action"))
        if action is None:
            raise Unsupported(f"there is no action {request.get('action')}")
        with locked(root):
            return action(root, params)
    return None


def main():
    for line in sys.stdin:
        request = json.loads(line)
        if request.get("method") is None:
            continue
        try:
            reply = {"result": answer(request)}
        except Exception as error:
            code = "invalid" if isinstance(error, Invalid) else "unsupported" if isinstance(error, Unsupported) else "internal"
            reply = {"error": {"code": code, "message": " ".join(str(error).split())}}
        print(json.dumps({"id": request.get("id"), **reply}), flush=True)
        if request["method"] == "shutdown":
            break


if __name__ == "__main__":
    main()
