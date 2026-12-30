"""Whether an iPhone still tells its apps that it is dark, after one tool or the other was the first to use it."""
import argparse, json, subprocess, sys, time
from pathlib import Path
import effects

shots, everytest, maestro, app, *order = sys.argv[1:]
EFFECT = {"name": "dark", "reads": ["was dark", "is dark"]}
FLOW = ["launchApp", {"setDarkMode": "enabled"}, {"assertVisible": "It is dark"}]


def simctl(*given):
    return subprocess.run(["xcrun", "simctl", *given], check=True, capture_output=True, text=True).stdout.strip()


def plain(device, phone):
    """The same without any tool."""
    phone.begin()
    simctl("launch", device, effects.APP)
    time.sleep(5)
    simctl("ui", device, "appearance", "dark")
    time.sleep(10)
    return phone.state()["was dark"]


for turn, first in enumerate(order, 1):
    device = simctl("create", f"{first} {turn}", "iPhone 17 Pro")
    simctl("bootstatus", device, "-b")
    options = argparse.Namespace(platform="ios", device=device, app=app, everytest=everytest, maestro=maestro)
    phone = effects.IPhone(options)
    said = {}
    for tool in (first, *(tool for tool in effects.TOOLS if tool != first)):
        phone.begin()
        why, read = effects.run(options, phone, tool, EFFECT, FLOW)
        said[tool] = [(why or "passed")[:70], read]
        simctl("io", device, "screenshot", f"{shots}/{first}-first-{turn}-{tool}.png")
        said[f"plain after {tool}"] = plain(device, phone)
    print(f"RESULT {first} first, phone {turn}: {json.dumps(said)}", flush=True)
    simctl("shutdown", device)
    simctl("delete", device)
