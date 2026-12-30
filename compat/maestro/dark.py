"""Which step before a flow keeps the app of the effects light."""
import argparse, json, subprocess, sys, threading, time
from pathlib import Path
import effects

options = argparse.Namespace(platform="ios", device=sys.argv[1], app=sys.argv[2], everytest=sys.argv[3], maestro=sys.argv[4])
SHOTS = Path(sys.argv[5])
EFFECT = {"name": "dark", "reads": ["was dark", "styles", "is dark"]}
FLOW = ["launchApp", {"setDarkMode": "enabled"}, {"assertVisible": "It is dark"}]
STEPS = {"privacy", "keychain", "spawn", "location", "ui"}


class Phone(effects.IPhone):
    left_out = set()

    def simctl(self, action, *given, check=True):
        if action in self.left_out and (action != "ui" or "light" in given):
            return ""
        return super().simctl(action, *given, check=check)


def told(phone):
    try:
        path = Path(phone.simctl("get_app_container", effects.APP, "data").strip(), "Documents", "told.json")
        return json.loads(path.read_text())
    except (OSError, ValueError, subprocess.SubprocessError) as error:
        return {"styles": type(error).__name__}


def watch(phone, name, over):
    began, last, shots = time.time(), None, 0
    while not over.wait(1):
        known = told(phone)
        now = (super(Phone, phone).simctl("ui", "appearance", check=False).strip(), known.get("styles"), known.get("was dark"))
        if now != last:
            print(f"SEEN {name} {time.time() - began:.0f} s: phone {now[0]}, styles {now[1]}, was dark {now[2]}", flush=True)
            last = now
            shots += 1
            subprocess.run(["xcrun", "simctl", "io", options.device, "screenshot", str(SHOTS / f"{name}-{shots}.png")], capture_output=True)


for tool, left_out in [("EveryTest", set()), ("Maestro", set()), ("EveryTest", STEPS), *(("EveryTest", {step}) for step in sorted(STEPS)), ("EveryTest", set())]:
    phone = Phone(options)
    phone.left_out = left_out
    phone.begin()
    name = f"{tool}-without-{'-'.join(sorted(left_out)) or 'nothing'}"
    over = threading.Event()
    watcher = threading.Thread(target=watch, args=(phone, name, over))
    watcher.start()
    why, read = effects.run(options, phone, tool, EFFECT, FLOW)
    over.set()
    watcher.join()
    print(f"RESULT {name}: {why or 'passed'} {json.dumps(read)}", flush=True)
