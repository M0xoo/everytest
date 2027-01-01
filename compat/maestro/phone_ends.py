"""Compares how each flow that measure.py times on an iPhone leaves the phone, read from outside both tools.

    phone_ends.py --device UDID --app Wikipedia.app --workspaces MAESTRO/e2e/workspaces --maestro PATH --everytest PATH [--only TEXT]

No time is taken here. EveryTest ends the app after a flow and Maestro leaves it open, so both get the same last step: they ask a
server of this script, which reads the phone with Apple's `simctl` before it answers. Every flow runs twice with each tool. How
much of the picture is different between two runs of the same tool is told as well: what moves by itself is no difference of tools.

Two differences are none of the flow's: `fails-app` ends on the home screen, where Maestro has the icon of its own helper, and
`typing` types a random number.
"""

import argparse
import json
import re
import shutil
import subprocess
import sys
import tempfile
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

import compare
import measure

PORT = 8792
LAST = f"  - evalScript: ${{http.get('http://127.0.0.1:{PORT}/end').ok}}\n"
SMALL = 440
# How far a colour may be off, of 255, before a point counts as different.
SHADE = 32
# The part of a picture that may be different: a caret that blinks, random digits.
PART = 0.01


def simctl(action, *given):
    return subprocess.run(["xcrun", "simctl", action, *given], check=True, capture_output=True, text=True).stdout


def points(picture):
    """The picture made small, as rows of colours."""
    with tempfile.TemporaryDirectory() as folder:
        small = Path(folder, "small.bmp")
        subprocess.run(["sips", "-Z", str(SMALL), "-s", "format", "bmp", str(picture), "--out", str(small)], check=True, capture_output=True)
        data = small.read_bytes()
    start, width, height, depth = (int.from_bytes(data[at : at + size], "little", signed=True) for at, size in ((10, 4), (18, 4), (22, 4), (28, 2)))
    step, row = depth // 8, (width * depth + 31) // 32 * 4
    return (width, abs(height)), [data[start + y * row + x * step :][:3] for y in range(abs(height)) for x in range(width)]


def apart(one, other):
    """The part of two pictures that is different."""
    (size, ours), (other_size, theirs) = points(one), points(other)
    if size != other_size:
        return 1.0
    return sum(any(abs(a - b) > SHADE for a, b in zip(p, q)) for p, q in zip(ours, theirs)) / len(ours)


class Reader:
    def __init__(self, options):
        self.device, self.folder = options.device, options.output.with_suffix("")
        self.media = Path.home() / "Library/Developer/CoreSimulator/Devices" / self.device / "data/Media/DCIM"
        self.name, self.ends = None, []
        self.folder.mkdir(parents=True, exist_ok=True)

    def pictures(self):
        return sum(path.is_file() for path in self.media.rglob("*"))

    def begin(self, name):
        self.name, self.ends, self.had = name, [], self.pictures()

    def shot(self, path):
        simctl("io", self.device, "screenshot", str(path))

    def read(self):
        """Once the screen stands still, or after a few looks."""
        path, before = self.folder / f"{self.name}.png", self.folder / "before.png"
        self.shot(path)
        for _ in range(5):
            path.replace(before)
            time.sleep(0.5)
            self.shot(path)
            if before.read_bytes() == path.read_bytes():
                break
        running = re.findall(r"UIKitApplication:([\w.-]+)\[", simctl("spawn", self.device, "launchctl", "list"))
        self.ends.append({
            "picture": str(path),
            "mode": simctl("ui", self.device, "appearance").strip(),
            "pictures added": self.pictures() - self.had,
            "apps": sorted(app for app in set(running) if app in ("com.apple.Preferences", "org.wikimedia.wikipedia", "com.apple.mobilesafari")),
        })


def with_last_step(flow, folder):
    """A copy of the folder of a flow, whose flow asks for a look at the phone when it ends, passed or failed."""
    copy = Path(folder, "flows")
    shutil.copytree(flow.parent, copy)
    head, line, body = flow.read_text().partition("\n---")
    hook = "\nonFlowComplete:\n"
    head = head.replace(hook, hook + LAST) if hook in head else f"{head}{hook}{LAST.rstrip()}"
    (copy / flow.name).write_text(head + line + body)
    return copy / flow.name


def make_ready(options):
    for app in ("com.apple.Preferences", "org.wikimedia.wikipedia"):
        subprocess.run(["xcrun", "simctl", "terminate", options.device, app], capture_output=True)
    simctl("ui", options.device, "appearance", "light")
    simctl("status_bar", options.device, "override", "--time", "9:41", "--batteryState", "charged", "--batteryLevel", "100")


def difference(theirs, ours):
    """What is not the same, and how much of the picture."""
    if not theirs or not ours:
        return ["not read: " + " and ".join(tool for tool, end in (("Maestro", theirs), ("EveryTest", ours)) if not end)], None
    names = [f"{name}: {theirs[name]} / {ours[name]}" for name in theirs if name != "picture" and theirs[name] != ours[name]]
    part = apart(theirs["picture"], ours["picture"])
    return names + ([f"{part:.1%} of the picture"] if part > PART else []), part


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--device", required=True)
    parser.add_argument("--app", required=True)
    parser.add_argument("--workspaces", type=Path, required=True)
    parser.add_argument("--maestro", default="maestro")
    parser.add_argument("--everytest", default="everytest")
    parser.add_argument("--only", default="")
    parser.add_argument("--output", type=Path, default=Path("phone-ends.json"))
    options = parser.parse_args()
    options.platform = "ios"
    reader = Reader(options)

    class Asked(BaseHTTPRequestHandler):
        def do_GET(self):
            try:
                reader.read()
            finally:
                self.send_response(200)
                self.end_headers()

        def log_message(self, *_):
            pass

    threading.Thread(target=ThreadingHTTPServer(("127.0.0.1", PORT), Asked).serve_forever, daemon=True).start()
    server = subprocess.Popen([sys.executable, str(measure.HERE / "server.py"), str(compare.PORT)], stderr=subprocess.DEVNULL)
    simctl("install", options.device, options.app)
    results, wrong = [], 0
    print("| flow | Maestro | EveryTest | the two ends | the same tool twice |\n| --- | --- | --- | --- | --- |")
    try:
        for group, flows, alone in measure.groups(options):
            for flow in [] if alone else flows:
                ends, said = {}, {}
                for time_ in (1, 2):
                    for tool in list(measure.TOOLS)[:: 1 if time_ == 1 else -1]:
                        make_ready(options)
                        reader.begin(f"{flow.stem}-{tool}-{time_}")
                        with tempfile.TemporaryDirectory() as folder:
                            _, _, cases = measure.TOOLS[tool](options, [str(with_last_step(flow, folder))], folder)
                        why = next(iter(cases.values()))[0] if cases else "did not run"
                        said[tool, time_] = "passes" if why is None else f"fails: {' '.join(why.split())[:120]}"
                        ends[tool, time_] = reader.ends[-1] if reader.ends else None
                both = [difference(ends["Maestro", n], ends["EveryTest", n]) for n in (1, 2)]
                twice = [difference(ends[tool, 1], ends[tool, 2])[1] for tool in measure.TOOLS]
                is_same = all(not names for names, _ in both)
                wrong += not is_same
                results.append({"flow": flow.stem, "group": group, "said": {f"{t} {n}": v for (t, n), v in said.items()}, "ends": {f"{t} {n}": v for (t, n), v in ends.items()}, "different": [names for names, _ in both], "parts": [part for _, part in both], "twice": twice})
                options.output.write_text(json.dumps(results, indent=1))
                verdicts = [" / ".join(said[tool, n] for n in (1, 2)) for tool in measure.TOOLS]
                shown = "the same" if is_same else "; ".join(dict.fromkeys(name for names, _ in both for name in names))
                print(f"| {flow.stem} | {verdicts[0]} | {verdicts[1]} | {shown} | {' and '.join('-' if part is None else f'{part:.1%}' for part in twice)} |", flush=True)
    finally:
        server.terminate()
    print(f"\n{len(results) - wrong} of {len(results)} flows leave the phone the same")


if __name__ == "__main__":
    main()
