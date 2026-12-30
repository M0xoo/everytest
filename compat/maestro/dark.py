"""Which way of asking tells the app of the effects that it is dark."""
import argparse, json, subprocess, sys, threading, time
from pathlib import Path
import effects

options = argparse.Namespace(platform="ios", device=sys.argv[1], app=sys.argv[2], everytest=sys.argv[3], maestro=sys.argv[4])
SHOTS = Path(sys.argv[5])
EFFECT = {"name": "dark", "reads": ["was dark", "is dark"]}
FLOW = ["launchApp", {"setDarkMode": "enabled"}, {"assertVisible": "It is dark"}]
STEPS = {"privacy", "keychain", "spawn", "location", "ui"}




def told(phone):
    return json.loads(Path(phone.simctl("get_app_container", effects.APP, "data").strip(), "Documents", "told.json").read_text())["was dark"]


def look(phone, name, over):
    """Once, late enough for the app to be dark. A picture may itself make the app look again."""
    if over.wait(25):
        return
    before = told(phone)
    subprocess.run(["xcrun", "simctl", "io", options.device, "screenshot", str(SHOTS / f"{name}.png")], capture_output=True)
    time.sleep(2)
    print(f"SEEN {name}: phone {phone.simctl('ui', 'appearance').strip()}, was dark {before}, after a picture {told(phone)}", flush=True)


for turn in 1, 2:
    for app in sys.argv[6:]:
        options.app = app
        phone = effects.IPhone(options)
        phone.begin()
        name = f"{Path(app).parent.name}-{turn}"
        over = threading.Event()
        looker = threading.Thread(target=look, args=(phone, name, over))
        looker.start()
        why, read = effects.run(options, phone, "EveryTest", EFFECT, FLOW)
        over.set()
        looker.join()
        print(f"RESULT {name}: {why or 'passed'} {json.dumps(read)}", flush=True)
