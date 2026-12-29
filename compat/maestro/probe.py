"""Why Android came out different: probe.py PART --device .. --app .. --maestro .. --everytest .. Not to be merged."""

import argparse
import json
import statistics
import subprocess
import time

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


PLACES = "dumpsys location | grep -E 'last location=|provider:|mock' | head -40"
ALLOW = "appops set com.android.shell android:mock_location allow"
WAYS = {
    "emulator, nobody listens": [],
    "test provider": [
        ALLOW,
        "cmd location providers add-test-provider gps",
        "cmd location providers set-test-provider-enabled gps true",
        "cmd location providers set-test-provider-location gps --location 52.3676,4.9041",
    ],
    "the same again": [
        "cmd location providers add-test-provider gps",
        "cmd location providers set-test-provider-enabled gps true",
        "cmd location providers set-test-provider-location gps --location 48.8584,2.2945 --accuracy 1",
    ],
    "removed": ["cmd location providers remove-test-provider gps"],
}


def places(phone):
    print(phone.shell("cmd location help | grep -A60 providers"), flush=True)
    for name, commands in WAYS.items():
        print(f"WAY {name}", flush=True)
        if not commands:
            phone.adb("emu", "geo", "fix", "4.9041", "52.3676")
        for command in commands:
            began = time.monotonic()
            print(f"  {command}: {phone.shell(command + ' 2>&1; echo code $?').strip()} ({time.monotonic() - began:.2f} s)", flush=True)
        time.sleep(3)
        told(phone, "place", PLACES)


def who_turns(options, phone, effect):
    asked = "settings get system user_rotation; logcat -d -v time | grep -iE 'freezeRotation|thawRotation|UiAutomation|user_rotation|everytest.Device|dev.mobile.maestro' | cut -c1-260 | tail -40"
    quiet = effects.without(effect["commands"], effect["proves"][0])
    for tool, commands in (("EveryTest", effect["commands"]), ("EveryTest", quiet), ("EveryTest", quiet), ("Maestro", effect["commands"]), ("EveryTest", quiet), ("Maestro", quiet)):
        phone.begin()
        why, state = effects.run(options, phone, tool, effect, commands)
        print(f"TURN {tool} {json.dumps(commands)}: {why or 'passes'} {json.dumps(state)}", flush=True)
        time.sleep(5)
        told(phone, "log", asked)


TURN_WITH = {
    "settings": "settings put system accelerometer_rotation 0; settings put system user_rotation {}",
    "wm": "wm user-rotation lock {}",
}
TURNED = "echo $(settings get system user_rotation) $(settings get system accelerometer_rotation) $(dumpsys window displays | grep -o -m1 'mUserRotation=[A-Z_0-9]*') $(dumpsys window displays | grep -o -m1 'mCurrentRotation=[A-Z_0-9]*')"


def stays_turned(phone):
    after = {
        "nothing": "true",
        "home": "input keyevent KEYCODE_HOME",
        "app": f"am start -W -n $(cmd package resolve-activity --brief {effects.APP} | tail -1) > /dev/null",
        "clear": f"pm clear {effects.APP} > /dev/null",
        "app again": f"am start -W -n $(cmd package resolve-activity --brief {effects.APP} | tail -1) > /dev/null",
        "look": "uiautomator dump /sdcard/look.xml > /dev/null",
    }
    for at in range(6):
        for way, turn in list(TURN_WITH.items())[:: 1 if at % 2 else -1]:
            for first, then in ((1, 0), (0, 2)):
                phone.shell(turn.format(first))
                time.sleep(3)
                print(f"STAYS {way} {at} {first} to {then}: before {phone.shell(TURNED).strip()} | {phone.shell(turn.format(then) + ' 2>&1').strip()}", end="", flush=True)
                for name, command in after.items():
                    phone.shell(command)
                    seen = []
                    for _ in range(4):
                        seen.append(phone.shell(TURNED).strip())
                        time.sleep(0.4)
                    print(f" | {name}: {' ; '.join(dict.fromkeys(seen))}", end="", flush=True)
                print(flush=True)
    print(phone.shell("wm help | grep -i -A6 rotation"), flush=True)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("part")
    for name in ("device", "app", "maestro", "everytest"):
        parser.add_argument(f"--{name}")
    options = parser.parse_args()
    options.platform = "android"
    known = {effect["name"]: effect for effect in yaml.safe_load((effects.SOURCE / "effects.yaml").read_text()) if "android" in effect["platforms"]}
    phone = effects.Android(options)
    if options.part == "stays-turned":
        stays_turned(phone)
    elif options.part == "places":
        places(phone)
    elif options.part == "who-turns":
        who_turns(options, phone, known["turned"])
    elif options.part == "left-behind":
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
