"""Compares what Maestro and EveryTest really do to a phone or a page, and not only what they say about it.

    effects.py web --maestro PATH --everytest PATH [--only PATTERN]
    effects.py android --device emulator-5554 --app effects.apk ...
    effects.py ios --device UDID --app Effects.app ...
    effects.py plant; cargo build --release; effects.py web --planted ...

Each tool runs every flow of effects/effects.yaml twice in a row, from the same beginning. After each run the state is read
from outside both tools: from the phone itself, from the log of an app, or from what a page tells its server. An effect is
proven when that state is the same for both after each run, and another one once the command is taken out of the flow. The
last is how a command is found that says it passed and does nothing. What is left without the command or the option has to be
the same for both as well, unless `left to itself` says why it cannot be. Where the tools differ on purpose, the file says what
each of them has to leave.

What changes nothing is in effects/both-ways.yaml: it has to pass in both tools where the screen is as it says, and to fail in
both where it is not. --planted instead sees to it that the bugs of effects/planted.yaml are found. It needs PyYAML.
"""

import argparse
import contextlib
import copy
import json
import os
import re
import shutil
import sqlite3
import subprocess
import tempfile
import struct
import threading
import time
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
# Two scrolls of Maestro's itself end some pixels apart, which shows or hides the lines of a row at the top and at the bottom.
AT_THE_EDGES = 2


class Listener(server.Echo):
    """Hears from the page what reached it."""

    told = {}
    one_by_one = threading.Lock()

    def do_POST(self):
        if self.path != "/did":
            return self.answer()
        said = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        # What a page says at almost the same time does not always arrive in its order.
        with Listener.one_by_one:
            if said["at"] >= Listener.told.get("at", 0):
                Listener.told = said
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

    def screen(self):
        self.shell("uiautomator dump /sdcard/effects.xml")
        texts = re.findall(r' text="([^"]+)"', self.shell("cat /sdcard/effects.xml"))
        # The apps that Maestro installs take room too.
        return {"on the screen": [text for text in texts if not text.endswith(" free")]}

    def begin(self):
        # The home screen is always upright, and gives the next app the side that the phone had before it. So it has to be turned
        # back while an app is still there.
        self.shell("settings put system accelerometer_rotation 0; settings put system user_rotation 0")
        time.sleep(1)
        self.shell("input keyevent KEYCODE_HOME; am force-stop com.android.settings")
        self.shell(f"pm clear {APP}")
        # As if someone had chosen the app for its links, which a browser gets otherwise.
        self.shell(f"pm set-app-links-user-selection --user 0 --package {APP} true effects.example")
        self.shell("am force-stop com.android.chrome")
        self.shell("cmd uimode night no; cmd connectivity airplane-mode disable")
        # It forgets the last place with this.
        self.shell("cmd location set-location-enabled false; cmd location set-location-enabled true")
        # Android takes no place that is 0, 0.
        self.adb("emu", "geo", "fix", "1", "1")
        self.adb("logcat", "-c")
        self.pictures = self.gallery()
        turned = self.shell("settings get system user_rotation").strip()
        if turned != "0":
            print(f"the phone does not turn back: user_rotation is {turned}", flush=True)

    def state(self):
        lines = self.adb("logcat", "-d", "-v", "raw", "-s", "Effects:I").splitlines()
        told = next((json.loads(line) for line in reversed(lines) if line.startswith("{")), {})
        granted = re.findall(r"(android\.permission\.\w+): granted=(\w+)", self.shell(f"dumpsys package {APP}"))
        front = re.search(r"ResumedActivity.*? (\S+)/", self.shell("dumpsys activity activities"))
        return {
            **told,
            "is running": bool(self.shell(f"pidof {APP}").strip()),
            "permissions": dict(sorted(granted)),
            "in front": front and front[1],
            "is dark": "yes" in self.shell("cmd uimode night"),
            "is offline": "enabled" in self.shell("cmd connectivity airplane-mode"),
            "turned": self.shell("settings get system user_rotation").strip(),
            "keyboard": "mInputShown=true" in self.shell("dumpsys input_method"),
            "added": sorted(size for number, size in self.gallery().items() if number not in self.pictures),
        }


class IPhone:
    def __init__(self, options):
        self.device, self.app = options.device, options.app
        self.data = Path.home() / "Library/Developer/CoreSimulator/Devices" / self.device / "data"

    def simctl(self, action, *given, check=True):
        return subprocess.run(["xcrun", "simctl", action, self.device, *given], check=check, capture_output=True, text=True).stdout

    def gallery(self):
        return {str(path): path.stat().st_size for path in (self.data / "Media/DCIM").rglob("*") if path.is_file()}

    def begin(self):
        self.simctl("uninstall", APP)
        self.simctl("install", self.app)
        self.simctl("privacy", "reset", "all", APP)
        self.simctl("keychain", "reset")
        self.simctl("ui", "appearance", "light")
        # Once it was told to open a link of an app, it does not ask again.
        self.simctl("spawn", "defaults", "delete", "com.apple.launchservices.schemeapproval", check=False)
        self.simctl("location", "set", "1,1")
        self.pictures = self.gallery()

    def state(self):
        told = Path(self.simctl("get_app_container", APP, "data").strip(), "Documents", "told.json")
        with contextlib.closing(sqlite3.connect(f"file:{self.data / 'Library/TCC/TCC.db'}?mode=ro", uri=True)) as known:
            granted = known.execute("select service, auth_value from access where client = ? order by service", [APP]).fetchall()
        return {
            **(json.loads(told.read_text()) if told.exists() else {}),
            "is running": f"UIKitApplication:{APP}[" in self.simctl("spawn", "launchctl", "list"),
            "permissions": dict(granted),
            "is dark": self.simctl("ui", "appearance").strip() == "dark",
            "added": sorted(size for path, size in self.gallery().items() if path not in self.pictures),
        }


PLATFORMS = {"web": Web, "android": Android, "ios": IPhone}


def without(commands, wanted):
    """The commands of a flow with one of them, or one option of it, taken out."""
    name, _, option = wanted.partition(".")
    left = []
    for command in copy.deepcopy(commands):
        if command == name and not option:
            continue
        if isinstance(command, dict) and name in command:
            if not option:
                continue
            if isinstance(command[name], dict):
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
    return {"picture": size or None, "is filmed": bool(films), "film is short": bool(films) and seconds_of(films[-1]) < 30}


def seconds_of(film):
    """As the head of an MP4 or of a WebM of ours says it, or 0."""
    data = film.read_bytes()
    if film.suffix == ".webm":
        said = re.search(rb"\x44\x89(?:\x88|\x01\0{6}\x08)(.{8})", data, re.DOTALL)
        return struct.unpack(">d", said[1])[0] / 1000 if said else 0
    at = data.find(b"mvhd") + 4
    if at < 4:
        return 0
    wide = data[at] == 1
    scale = at + (20 if wide else 12)
    length = int.from_bytes(data[scale + 4 : scale + (12 if wide else 8)], "big")
    return length / int.from_bytes(data[scale : scale + 4], "big")


def run(options, phone, tool, effect, commands):
    """What a tool says about a flow, and what the state is afterwards."""
    with tempfile.TemporaryDirectory() as folder:
        folder = Path(folder)
        for picture in SOURCE.glob("*.png"):
            shutil.copy(picture, folder)
        head = {"url": PAGE} if options.platform == "web" else {"appId": effect.get("app", APP)}
        flow = folder / f"{effect['name']}.yaml"
        flow.write_text(f"{yaml.safe_dump(head)}---\n{yaml.safe_dump([*effect.get('first', []), *commands] or NOTHING, sort_keys=False)}")
        theirs = Path.home() / ".maestro" / "tests"
        before = set(theirs.glob("*"))
        done, _, cases = TOOLS[tool](options, [str(flow)], folder)
        why = done.stdout[:300] + done.stderr[:600] if not cases else next(iter(cases.values()))[0]
        time.sleep(effect.get("after", 0))
        state = {**phone.state(), **(phone.screen() if "on the screen" in effect["reads"] else {}), **pictures_of([folder, *(set(theirs.glob("*")) - before)])}
    read = {name: state.get(name) for name in effect["reads"]}
    if "like" in effect:
        read = {name: bool(re.fullmatch(effect["like"], str(value))) or value for name, value in read.items()}
    return why, read


def is_same(one, other):
    for name in one:
        if name in ABOUT and one[name] and other[name]:
            if abs(one[name] - other[name]) > ABOUT[name] * max(abs(one[name]), abs(other[name])):
                return False
        elif name == "on the screen" and one[name] and other[name]:
            if len(set(one[name]) ^ set(other[name])) > AT_THE_EDGES:
                return False
        elif one[name] != other[name]:
            return False
    return True


def part_of(options, whole):
    at, parts = map(int, options.part.split("/"))
    return whole[at - 1 :: parts]


def both_ways(options, phone):
    """Whether what checks, finds and decides says yes and no where both tools have to."""
    checks = [check for check in yaml.safe_load((SOURCE / "both-ways.yaml").read_text()) if options.platform in check.get("platforms", PLATFORMS)]
    checks = [check for check in part_of(options, checks) if re.search(options.only, " ".join(check["proves"]))]
    if not checks:
        return []
    head = {"url": PAGE} if options.platform == "web" else {"appId": APP}
    said = {}
    for tool, check_with in TOOLS.items():
        phone.begin()
        with tempfile.TemporaryDirectory() as folder:
            shutil.copytree(SOURCE / "parts", Path(folder, "flows", "parts"))
            part = Path(folder, "flows", "parts", "part.yaml")
            part.write_text(f"{yaml.safe_dump(head)}---\n{part.read_text()}")
            for at, check in enumerate(checks):
                for way in ("holds", "not"):
                    name = f"{way}-{at}"
                    above = yaml.safe_dump({**head, "name": name, **check.get("head", {}), **(check.get("head of not", {}) if way == "not" else {})}, sort_keys=False)
                    Path(folder, "flows", f"{name}.yaml").write_text(f"{above}---\n{yaml.safe_dump(check[way], sort_keys=False)}")
            done, _, cases = check_with(options, [str(Path(folder, "flows"))], folder)
        if not cases:
            raise SystemExit(f"{tool} did not run what goes both ways:\n{done.stdout[-2000:]}\n{done.stderr[-2000:]}")
        said[tool] = cases
    results = []
    for at, check in enumerate(checks):
        wrong = []
        for tool, cases in said.items():
            fails = lambda why: why is not None
            holds = fails if tool in check.get("never holds in", []) else lambda why: why is None
            for way, is_right in (("holds", holds), ("not", fails)):
                why = cases.get(f"{way}-{at}", ("it did not run",))[0]
                if f"{way}-{at}" not in cases or not is_right(why):
                    wrong.append(f"{tool} {'fails where it holds: ' + ' '.join(why.split())[:200] if why else 'passes where it does not hold'}")
        results.append({"proves": check["proves"], "wrong": wrong, "is alike": "never holds in" not in check})
    return results


def told(options):
    """Whether what a flow is called, and what it is about, comes out of both tools, and tags choose between flows."""
    if not re.search(options.only, "flow.name flow.tags flow.properties any command.label"):
        return []
    head = {"url": PAGE} if options.platform == "web" else {"appId": APP}
    about = {**head, "name": "Told by its name", "tags": ["kept"], "properties": {"owner": "Ada"}}
    wrong = {"flow.name": [], "flow.tags": [], "flow.properties": [], "any command.label": []}
    for tool, check_with in TOOLS.items():
        with tempfile.TemporaryDirectory() as folder:
            flows = Path(folder, "flows")
            flows.mkdir()
            Path(flows, "config.yaml").write_text(yaml.safe_dump({"excludeTags": ["left-out"]}))
            Path(flows, "left.yaml").write_text(f"{yaml.safe_dump({**head, 'name': 'Left out', 'tags': ['left-out']})}---\n{yaml.safe_dump(NOTHING)}")
            path = Path(flows, "file.yaml")
            path.write_text(f"{yaml.safe_dump(about)}---\n{yaml.safe_dump([{'assertTrue': {'condition': '${false}', 'label': 'A step of its own'}}])}")
            _, _, cases = check_with(options, [str(flows)], folder)
            names = set(cases or {})
            if "Told by its name" not in names or "file" in names:
                wrong["flow.name"].append(f"{tool} tells {sorted(names)}")
            if "Told by its name" not in names or "Left out" in names:
                wrong["flow.tags"].append(f"{tool} runs {sorted(names)}")
            theirs = Path.home() / ".maestro" / "tests"
            before = set(theirs.glob("*"))
            done, _, _ = check_with(options, [str(path)], folder)
            # Where nobody watches, Maestro tells its steps only to its log.
            logs = "".join(log.read_text(errors="replace") for run in set(theirs.glob("*")) - before for log in run.rglob("maestro.log"))
            report = Path(folder, f"{tool.lower()}.xml").read_text()
            if not re.search(r'<property name="owner" value="Ada"', report):
                wrong["flow.properties"].append(f"{tool} reports {report[:600]}")
            if "A step of its own" not in done.stdout + done.stderr + report + logs:
                wrong["any command.label"].append(f"{tool} says {(done.stdout + done.stderr)[:600]}")
    return [{"proves": [name], "wrong": [" ".join(why.split()) for why in whys], "is alike": True} for name, whys in wrong.items()]


def bugs():
    return yaml.safe_load((SOURCE / "planted.yaml").read_text())


def plant():
    path = compare.HERE.parents[1] / "crates/engine/src/native/maestro.ts"
    code = path.read_text()
    for bug in bugs():
        if code.count(bug["old"]) != 1:
            raise SystemExit(f"{bug['name']} has no place in {path}")
        code = code.replace(bug["old"], f"if (process.env.PLANTED === {json.dumps(bug['name'])}) {{ {bug['new']} }} else {{ {bug['old']} }}")
    path.write_text(code)


def find_planted(options, phone, effects):
    """Whether every bug that is in this build makes its effect another one."""
    missed = 0
    print("| planted bug | what the effect says |\n| --- | --- |")
    for bug in bugs():
        effect = next((effect for effect in effects if effect["name"] == bug["effect"]), None)
        if effect is None:
            continue
        os.environ.pop("PLANTED", None)
        sound = compared(options, phone, effect)["wrong"]
        os.environ["PLANTED"] = bug["name"]
        wrong = [why for why in compared(options, phone, effect)["wrong"] if "Maestro leaves" in why]
        missed += bool(sound) or not wrong
        said = f"wrong without the bug too: {sound[0]}" if sound else wrong[0] if wrong else "MISSED"
        print(f"| {bug['name']} | {said.replace('|', '/')} |", flush=True)
    raise SystemExit(missed > 0)


def because(why):
    return f" ({' '.join(why.split())[:300]})" if why else ""


def compared(options, phone, effect):
    found = {"name": effect["name"], "proves": effect["proves"], "runs": {}, "without": {}, "left to itself": [], "wrong": []}
    for tool in TOOLS:
        phone.begin()
        found["runs"][tool] = [run(options, phone, tool, effect, effect["commands"]) for _ in range(2)]
        for at, (why, _) in enumerate(found["runs"][tool]):
            if why is not None:
                found["wrong"].append(f"{tool} fails in run {at + 1}: {' '.join(why.split())[:600]}")
    theirs, ours = found["runs"].values()
    for tool, meant in effect.get("on purpose", {}).items():
        for at, (_, state) in enumerate(found["runs"][tool]):
            if any(state[name] != value for name, value in meant.items()):
                found["wrong"].append(f"after run {at + 1} {tool} leaves {json.dumps(state)} instead of {json.dumps(meant)}")
    for at in range(2):
        if "on purpose" not in effect and not is_same(theirs[at][1], ours[at][1]):
            found["wrong"].append(f"after run {at + 1} Maestro leaves {json.dumps(theirs[at][1])}, EveryTest {json.dumps(ours[at][1])}")
    for wanted in effect["proves"]:
        phone.begin()
        why, state = run(options, phone, "EveryTest", effect, without(effect["commands"], wanted))
        found["without"][wanted] = state
        if is_same(state, ours[0][1]):
            found["wrong"].append(f"without {wanted} the state is the same: {json.dumps(state)}")
        if "on purpose" in effect:
            continue
        # What is left when it is not said has to be the same as well.
        phone.begin()
        their_why, other = run(options, phone, "Maestro", effect, without(effect["commands"], wanted))
        said = f"without {wanted} Maestro leaves {json.dumps(other)}{because(their_why)}, EveryTest {json.dumps(state)}{because(why)}"
        if wanted in effect.get("left to itself", {}):
            found["left to itself"].append(f"{said}: {effect['left to itself'][wanted]}")
        # Of what is random it can only be said that it is not as the flow wants it.
        elif True in other.values() or True in state.values() if "like" in effect else not is_same(other, state):
            found["wrong"].append(said)
    return found


def save(options, effects, ways):
    options.output.write_text(json.dumps({"platform": options.platform, "effects": effects, "both ways": ways}, indent=1))


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("platform", choices=[*PLATFORMS, "plant"])
    parser.add_argument("--device")
    parser.add_argument("--app")
    parser.add_argument("--maestro", default="maestro")
    parser.add_argument("--everytest", default="everytest")
    parser.add_argument("--only", default="")
    parser.add_argument("--part", default="1/1", help="2/3 is the second of three parts")
    parser.add_argument("--planted", action="store_true", help="find the bugs that `plant` put into this build")
    parser.add_argument("--output", type=Path, default=Path("effects.json"))
    options = parser.parse_args()
    if options.platform == "plant":
        return plant()
    effects = [effect for effect in yaml.safe_load((SOURCE / "effects.yaml").read_text()) if options.platform in effect["platforms"]]
    phone, results = PLATFORMS[options.platform](options), []
    if options.planted:
        find_planted(options, phone, effects)
    if options.platform == "ios":
        # When Maestro is the first to use a new simulator, the apps on it stay light, whoever makes it dark (3 of 3, and none of
        # 4 that EveryTest was the first on).
        phone.begin()
        commands = ["launchApp", {"setDarkMode": "enabled"}, {"assertVisible": "It is dark"}]
        why, _ = run(options, phone, "EveryTest", {"name": "first", "reads": []}, commands)
        if why:
            raise SystemExit(f"the phone does not get dark: {why}")
    print("| effect | proves | |\n| --- | --- | --- |")
    for effect in part_of(options, effects):
        if not re.search(options.only, effect["name"]):
            continue
        results.append(compared(options, phone, effect))
        save(options, results, [])
        proves, wrong = ", ".join(effect["proves"]), "<br>".join(results[-1]["wrong"])
        said = wrong.replace("|", "/") or ("differs on purpose: " + json.dumps(results[-1]["runs"]) if "on purpose" in effect else "<br>".join(["same effect", *results[-1]["left to itself"]]).replace("|", "/"))
        print(f"| {effect['name']} | {proves} | {said} |", flush=True)
    ways = [*both_ways(options, phone), *told(options)]
    save(options, results, ways)
    print("\n| check | |\n| --- | --- |")
    for way in ways:
        print(f"| {', '.join(way['proves'])} | {'<br>'.join(way['wrong']).replace('|', '/') or 'proven both ways'} |")
    wrong = sum(bool(result["wrong"]) for result in results)
    print(f"\n{len(results) - wrong} of {len(results)} effects are as they have to be, {sum(not way['wrong'] for way in ways)} of {len(ways)} checks are proven both ways")
    raise SystemExit(wrong > 0 or any(way["wrong"] for way in ways))


if __name__ == "__main__":
    main()
