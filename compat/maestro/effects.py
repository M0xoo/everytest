"""Compares what Maestro and EveryTest really do to a phone or a page, and not only what they say about it.

    effects.py web --maestro PATH --everytest PATH [--only NAME]
    effects.py android --device emulator-5554 --app effects.apk ...

Each tool runs every flow of effects/effects.yaml twice in a row, from the same beginning. After each run the state is read
from outside both tools: from the phone itself, from the log of an app, or from what a page tells its server. An effect is
proven when that state is the same for both after each run, and another one once the command is taken out of the flow. The
last is how a command is found that says it passed and does nothing. It needs PyYAML.
"""

import argparse
import copy
import json
import re
import shutil
import subprocess
import tempfile
import threading
from http.server import ThreadingHTTPServer
from pathlib import Path

import yaml

import compare
import server

APP = "dev.everytest.effects"
PAGE = f"http://127.0.0.1:{compare.PORT}/effects.html"
SOURCE = compare.HERE / "effects"
TOOLS = {"Maestro": compare.with_maestro, "EveryTest": compare.with_everytest}
NOTHING = [{"evalScript": "${1}"}]
# Pixels that a finger moves a page by are never quite the same twice.
ABOUT = {"scrolled": 0.1}


class Listener(server.Echo):
    """Hears from the page what reached it."""

    told = {}

    def do_POST(self):
        if self.path != "/did":
            return self.answer()
        Listener.told = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        self.send_response(204)
        self.end_headers()


class Web:
    def __init__(self, options):
        threading.Thread(target=ThreadingHTTPServer(("127.0.0.1", compare.PORT), Listener).serve_forever, daemon=True).start()

    def begin(self):
        Listener.told = {}

    def state(self):
        return dict(Listener.told)


class Android:
    def __init__(self, options):
        self.device = options.device
        self.adb("install", "-r", options.app)

    def adb(self, *command):
        return subprocess.run(["adb", "-s", self.device, *command], check=True, capture_output=True, text=True).stdout

    def shell(self, command):
        return self.adb("shell", f"{command} || true")

    def gallery(self):
        said = self.shell("content query --uri content://media/external/images/media --projection _id:_size")
        return dict(re.findall(r"_id=(\d+), _size=(\d+)", said))

    def begin(self):
        self.shell("input keyevent KEYCODE_HOME")
        self.shell(f"pm clear {APP}")
        self.shell("cmd uimode night no; cmd connectivity airplane-mode disable")
        self.shell("settings put system accelerometer_rotation 0; settings put system user_rotation 0")
        self.adb("emu", "geo", "fix", "0", "0")
        self.adb("logcat", "-c")
        self.pictures = self.gallery()

    def state(self):
        lines = self.adb("logcat", "-d", "-v", "raw", "-s", "Effects:I").splitlines()
        told = next((json.loads(line) for line in reversed(lines) if line.startswith("{")), {})
        granted = re.findall(r"(android\.permission\.\w+): granted=(\w+)", self.shell(f"dumpsys package {APP}"))
        place = re.search(r"last location=Location\[gps (-?[\d.]+),(-?[\d.]+)", self.shell("dumpsys location"))
        front = re.search(r"ResumedActivity.*? (\S+)/", self.shell("dumpsys activity activities"))
        return {
            **told,
            "is running": bool(self.shell(f"pidof {APP}").strip()),
            "permissions": dict(sorted(granted)),
            "place": place and [round(float(side), 4) for side in place.groups()],
            "in front": front and front[1],
            "is dark": "yes" in self.shell("cmd uimode night"),
            "is offline": "enabled" in self.shell("cmd connectivity airplane-mode"),
            "turned": self.shell("settings get system user_rotation").strip(),
            "keyboard": "mInputShown=true" in self.shell("dumpsys input_method"),
            "added": sorted(size for number, size in self.gallery().items() if number not in self.pictures),
        }


PLATFORMS = {"web": Web, "android": Android}


def without(commands, wanted):
    """The commands of a flow with one of them, or one option of it, taken out."""
    name, _, option = wanted.partition(".")
    left = []
    for command in copy.deepcopy(commands):
        if command == name:
            continue
        if isinstance(command, dict) and name in command:
            if not option:
                continue
            command[name].pop(option, None)
            command = command if command[name] else name
        left.append(command)
    if left == commands:
        raise SystemExit(f"{wanted} is not in the flow")
    return left


def pictures_of(folders):
    """The size of the last picture that a flow took, and whether it left a film."""
    found = [path for folder in folders for path in folder.rglob("*") if path.is_file()]
    shots = sorted((path for path in found if path.name == "shot.png"), key=lambda path: path.stat().st_mtime)
    size = shots and [int.from_bytes(shots[-1].read_bytes()[at : at + 4], "big") for at in (16, 20)]
    films = [path for path in found if path.name in ("film.mp4", "film.webm") and path.stat().st_size > 1000]
    return {"picture": size or None, "is filmed": bool(films)}


def run(options, phone, tool, effect, commands):
    """What a tool says about a flow, and what the state is afterwards."""
    with tempfile.TemporaryDirectory() as folder:
        folder = Path(folder)
        for picture in SOURCE.glob("*.png"):
            shutil.copy(picture, folder)
        head = {"url": PAGE} if options.platform == "web" else {"appId": APP}
        flow = folder / f"{effect['name']}.yaml"
        flow.write_text(f"{yaml.safe_dump(head)}---\n{yaml.safe_dump(commands or NOTHING, sort_keys=False)}")
        theirs = Path.home() / ".maestro" / "tests"
        before = set(theirs.glob("*"))
        done, _, cases = TOOLS[tool](options, [str(flow)], folder)
        why = done.stdout[-600:] + done.stderr[-600:] if not cases else next(iter(cases.values()))[0]
        state = {**phone.state(), **pictures_of([folder, *(set(theirs.glob("*")) - before)])}
    read = {name: state.get(name) for name in effect["reads"]}
    if "like" in effect:
        read = {name: bool(re.fullmatch(effect["like"], str(value))) or value for name, value in read.items()}
    return why, read


def is_same(one, other):
    for name in one:
        if name in ABOUT and one[name] and other[name]:
            if abs(one[name] - other[name]) > ABOUT[name] * max(abs(one[name]), abs(other[name])):
                return False
        elif one[name] != other[name]:
            return False
    return True


def compared(options, phone, effect):
    found = {"name": effect["name"], "proves": effect["proves"], "runs": {}, "without": {}, "wrong": []}
    for tool in TOOLS:
        phone.begin()
        found["runs"][tool] = [run(options, phone, tool, effect, effect["commands"]) for _ in range(2)]
        for at, (why, _) in enumerate(found["runs"][tool]):
            if why is not None:
                found["wrong"].append(f"{tool} fails in run {at + 1}: {' '.join(why.split())[:300]}")
    theirs, ours = found["runs"].values()
    for at in range(2):
        if not is_same(theirs[at][1], ours[at][1]):
            found["wrong"].append(f"after run {at + 1} Maestro leaves {json.dumps(theirs[at][1])}, EveryTest {json.dumps(ours[at][1])}")
    for wanted in effect["proves"]:
        phone.begin()
        _, state = run(options, phone, "EveryTest", effect, without(effect["commands"], wanted))
        found["without"][wanted] = state
        if is_same(state, ours[0][1]):
            found["wrong"].append(f"without {wanted} the state is the same: {json.dumps(state)}")
    return found


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("platform", choices=PLATFORMS)
    parser.add_argument("--device")
    parser.add_argument("--app")
    parser.add_argument("--maestro", default="maestro")
    parser.add_argument("--everytest", default="everytest")
    parser.add_argument("--only", default="")
    parser.add_argument("--output", type=Path, default=Path("effects.json"))
    options = parser.parse_args()
    effects = [effect for effect in yaml.safe_load((SOURCE / "effects.yaml").read_text()) if options.platform in effect["platforms"]]
    phone, results = PLATFORMS[options.platform](options), []
    print("| effect | proves | |\n| --- | --- | --- |")
    for effect in effects:
        if options.only not in effect["name"]:
            continue
        results.append(compared(options, phone, effect))
        options.output.write_text(json.dumps({"platform": options.platform, "effects": results}, indent=1))
        proves, wrong = ", ".join(effect["proves"]), "<br>".join(results[-1]["wrong"])
        print(f"| {effect['name']} | {proves} | {wrong.replace('|', '/') or 'same effect'} |", flush=True)
    wrong = sum(bool(result["wrong"]) for result in results)
    print(f"\n{len(results) - wrong} of {len(results)} effects are the same")
    raise SystemExit(wrong > 0)


if __name__ == "__main__":
    main()
