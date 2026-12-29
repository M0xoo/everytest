"""Why Android came out different: probe.py PART --device .. --app .. --maestro .. --everytest .. Not to be merged."""

import argparse
import json
import statistics
import subprocess

import yaml

import effects

ROTATION = "settings get system user_rotation; settings get system accelerometer_rotation; dumpsys settings | grep -E 'user_rotation|accelerometer_rotation' | tail -8; dumpsys window displays | grep -E -m4 'mUserRotation|mCurrentRotation|mRotation='"
PLACE = "dumpsys location | grep -i -E 'last location=|last mock|enabled=|listeners|gps provider|network provider' | head -20"


def times(options, phone, effect, count):
    found = {tool: [] for tool in effects.TOOLS}
    for at in range(count):
        for tool in list(found)[:: 1 if at % 2 else -1]:
            phone.begin()
            why, state = effects.run(options, phone, tool, effect, effect["commands"])
            found[tool].append(state)
            print(f"{effect['name']} {at} {tool} {why or 'passes'} {json.dumps(state)}", flush=True)
    for tool, states in found.items():
        for name in effect["reads"]:
            values = [state[name] for state in states if isinstance(state[name], (int, float))]
            if values:
                print(f"MEDIAN {effect['name']} {tool} {name}: {statistics.median(values)}, {min(values)} to {max(values)}, {len(values)} of {count}, {sorted(values)}", flush=True)


def told(phone, what, command):
    print(f"  {what}:\n" + "\n".join("    " + line.strip() for line in phone.shell(command).splitlines()), flush=True)


def steps(options, phone, effect, command):
    for tool, commands in (("Maestro", effect["commands"]), ("EveryTest", effect["commands"]), ("EveryTest", effects.without(effect["commands"], effect["proves"][0])), ("Maestro", effects.without(effect["commands"], effect["proves"][0]))):
        print(f"{effect['name']}, {tool}: {json.dumps(commands)}", flush=True)
        phone.begin()
        told(phone, "after begin", command)
        why, state = effects.run(options, phone, tool, effect, commands)
        print(f"  {why or 'passes'} {json.dumps(state)}", flush=True)
        told(phone, "after the run", command)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("part")
    for name in ("device", "app", "maestro", "everytest"):
        parser.add_argument(f"--{name}")
    options = parser.parse_args()
    options.platform = "android"
    known = {effect["name"]: effect for effect in yaml.safe_load((effects.SOURCE / "effects.yaml").read_text()) if "android" in effect["platforms"]}
    phone = effects.Android(options)
    if options.part == "left-behind":
        for name, command in (("turned", ROTATION), ("upside-down", ROTATION), ("place", PLACE), ("journey", PLACE)):
            steps(options, phone, known[name], command)
    elif options.part == "pictures":
        for name, wait in (("picture-at-once", []), ("picture-when-still", ["waitForAnimationToEnd"])):
            same = ["launchApp", {"assertVisible": "Tap me"}, *wait, {"takeScreenshot": "same"}, {"assertScreenshot": "same"}]
            times(options, phone, {"name": name, "reads": ["is running"], "commands": same}, 15)
    else:
        times(options, phone, known[options.part], 25)


if __name__ == "__main__":
    main()
