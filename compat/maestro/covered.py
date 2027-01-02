#!/usr/bin/env python3
"""Which of Maestro's commands and options do the same in EveryTest, which do another thing on purpose, which
do not exist on a platform, and which are open.

What changes something does the same once effects.py has seen the same state after both tools, and another state without it. What
changes nothing does so once it held where it has to and failed where it has to, in both. That both tools passed a flow proves
neither: those commands are open, with a note.

    covered.py --workspaces MAESTRO/e2e/workspaces RESULT.json...

The results are those of measure.py. It needs PyYAML. A flow that has to fail proves nothing here, as nobody knows which
of its commands ran.
"""

import argparse
import json
from pathlib import Path

import yaml

HERE = Path(__file__).resolve().parent
FOLDERS = {"android": "flows", "ios": "ios", "web": "web"}

# As Maestro 2.14.0 reads them.
SELECTOR = "text id width height tolerance point below above leftOf rightOf containsChild containsDescendants childOf traits index enabled selected checked focused css"
TAP = "retryTapIfNoChange waitUntilVisible repeat delay waitToSettleTimeoutMs"
COMMANDS = {
    "tapOn": "", "doubleTapOn": "", "longPressOn": "", "assertVisible": "", "assertNotVisible": "", "copyTextFrom": "",
    "back": "", "clearKeychain": "", "hideKeyboard": "", "pasteText": "", "scroll": "", "stopRecording": "",
    "toggleAirplaneMode": "", "toggleDarkMode": "", "assertDarkMode": "", "assertLightMode": "", "assertNoDefectsWithAI": "",
    "inputRandomEmail": "", "inputRandomPersonName": "", "inputRandomCityName": "", "inputRandomCountryName": "",
    "inputRandomColorName": "", "inputRandomText": "length", "inputRandomNumber": "length",
    "addMedia": "files", "assertScreenshot": "path thresholdPercentage cropOn", "assertTrue": "condition", "assertWithAI": "assertion",
    "clearState": "appId", "eraseText": "charactersToErase", "evalScript": "script", "extendedWaitUntil": "visible notVisible timeout",
    "extractTextWithAI": "query outputVariable", "inputText": "text", "killApp": "appId",
    "launchApp": "appId url clearState clearKeychain stopApp permissions arguments", "openLink": "link browser autoVerify", "pressKey": "key",
    "repeat": "times while commands", "retry": "maxRetries file commands env", "runFlow": "file when env commands",
    "runScript": "file env when",
    "scrollUntilVisible": "direction element timeout speed visibilityPercentage centerElement waitToSettleTimeoutMs",
    "setAirplaneMode": "value", "setClipboard": "text", "setDarkMode": "value", "setLocation": "latitude longitude",
    "setOrientation": "orientation", "setPermissions": "appId url permissions", "startRecording": "path", "stopApp": "appId",
    "swipe": "direction start end from duration waitToSettleTimeoutMs", "takeScreenshot": "path cropOn", "travel": "points speed",
    "waitForAnimationToEnd": "timeout",
}
GROUPS = {
    "selector": SELECTOR, "tap": TAP, "condition": "platform visible notVisible true", "any command": "label optional",
    "flow": "name appId url tags env onFlowStart onFlowComplete properties",
}
KNOWN = [name for command, options in COMMANDS.items() for name in [command, *(f"{command}.{option}" for option in options.split())]]
KNOWN += [f"{group}.{option}" for group, options in GROUPS.items() for option in options.split()]

CLOUD = "missing: it asks Maestro's paid cloud, and is an error here"
DOUBLE = "on the web two clicks and no double click, as with Maestro 2.14.0; on a phone it depends on the time between the two"
ENABLED = "on the web, Maestro 2.14.0 knows of nothing whether it is enabled, and never finds anything with it"
AT_ONCE = "on Android right after a start: Maestro's finger moves nothing, EveryTest's does"
NOTES = {
    "assertNoDefectsWithAI": CLOUD, "assertWithAI": CLOUD, "assertWithAI.assertion": CLOUD,
    "extractTextWithAI": CLOUD, "extractTextWithAI.query": CLOUD, "extractTextWithAI.outputVariable": CLOUD,
    "doubleTapOn": DOUBLE, "selector.enabled": ENABLED,
    "scroll": AT_ONCE, "swipe": AT_ONCE,
}
# What changes a phone, a page or a file. That both tools say it passed does not prove it: effects.py has to have seen it.
CHANGES = set("""tapOn doubleTapOn longPressOn back clearKeychain hideKeyboard pasteText scroll toggleAirplaneMode toggleDarkMode
    inputRandomEmail inputRandomPersonName inputRandomCityName inputRandomCountryName inputRandomColorName inputRandomText
    inputRandomNumber addMedia clearState copyTextFrom eraseText inputText killApp launchApp openLink pressKey scrollUntilVisible
    setAirplaneMode setClipboard setDarkMode setLocation setOrientation setPermissions startRecording stopRecording stopApp swipe
    takeScreenshot travel tap waitForAnimationToEnd""".split())
# Options that an effect only proves when it was taken out of the flow by itself, as the state is the same without them.
QUIET = set("""swipe.duration swipe.waitToSettleTimeoutMs scrollUntilVisible.timeout scrollUntilVisible.speed
    scrollUntilVisible.visibilityPercentage scrollUntilVisible.centerElement scrollUntilVisible.waitToSettleTimeoutMs travel.speed waitForAnimationToEnd.timeout
    tap.delay tap.retryTapIfNoChange tap.waitUntilVisible tap.waitToSettleTimeoutMs tap.repeat launchApp.clearState launchApp.stopApp
    launchApp.permissions launchApp.arguments launchApp.clearKeychain eraseText.charactersToErase inputRandomText.length
    inputRandomNumber.length takeScreenshot.cropOn openLink.browser openLink.autoVerify""".split())
# What Maestro 2.14.0 takes and then does nothing with there, by the code of its three drivers. EveryTest does the same.
CSS = "selector.css"  # finds nothing on a phone
URL = "flow.url"  # makes it a flow for the web
NOT_THERE = {
    "android": {"clearKeychain", "launchApp.clearKeychain", "scrollUntilVisible.visibilityPercentage", CSS, URL},
    "ios": {"back", "toggleAirplaneMode", "setAirplaneMode", "setAirplaneMode.value", "openLink.browser", "openLink.autoVerify", "tap.retryTapIfNoChange", CSS, URL},
    "web": {
        "addMedia", "addMedia.files", "clearKeychain", "hideKeyboard", "killApp", "killApp.appId", "launchApp.clearKeychain",
        "launchApp.permissions", "launchApp.stopApp", "openLink.autoVerify", "openLink.browser", "setAirplaneMode",
        "setAirplaneMode.value", "setOrientation", "setOrientation.orientation", "setPermissions", "setPermissions.appId",
        "setPermissions.permissions", "setPermissions.url", "stopApp", "stopApp.appId", "toggleAirplaneMode",
        "scrollUntilVisible.speed", "scrollUntilVisible.waitToSettleTimeoutMs", "swipe.waitToSettleTimeoutMs", "tap.waitToSettleTimeoutMs",
    },
}
ON_ELEMENTS = {"tapOn", "doubleTapOn", "longPressOn", "assertVisible", "assertNotVisible", "copyTextFrom"}
HOLDS_SELECTOR = {"cropOn", "element", "from", "visible", "notVisible"}
IS_SELECTOR = {"below", "above", "leftOf", "rightOf", "containsChild", "childOf"}


def of_selector(given):
    if not isinstance(given, dict):
        yield "selector.text"
        return
    for name, value in given.items():
        if name in SELECTOR.split():
            yield f"selector.{name}"
        elif name in TAP.split():
            yield f"tap.{name}"
        elif name in ("label", "optional"):
            yield f"any command.{name}"
        for inner in [value] if name in IS_SELECTOR else value if name == "containsDescendants" else []:
            yield from of_selector(inner)


def of_condition(given):
    for name, value in given.items():
        yield "condition.true" if name is True else f"condition.{name}"
        if name in HOLDS_SELECTOR:
            yield from of_selector(value)


def of_commands(commands, folder):
    for command in commands or []:
        name, given = (command, None) if isinstance(command, str) else next(iter(command.items()))
        yield name
        if name in ON_ELEMENTS:
            yield from of_selector(given)
            continue
        options = COMMANDS.get(name, "").split()
        if not isinstance(given, dict):
            if given is not None and options:
                yield f"{name}.{'link' if name == 'openLink' else options[0]}"
            given = {"file": given} if name in ("runFlow", "retry") and given else {}
        for option, value in given.items():
            yield f"any command.{option}" if option in ("label", "optional") else f"{name}.{option}"
            if option in HOLDS_SELECTOR:
                yield from of_selector(value)
            elif option in ("when", "while"):
                yield from of_condition(value)
            elif option == "commands":
                yield from of_commands(value, folder)
        if name in ("runFlow", "retry") and given.get("file") and "$" not in given["file"]:
            yield from of_flow(folder / given["file"])


def of_flow(path):
    config, commands = yaml.safe_load_all(path.read_text())
    for name, value in config.items():
        yield f"flow.{name}"
        if name in ("onFlowStart", "onFlowComplete"):
            yield from of_commands(value, path.parent)
    yield from of_commands(commands, path.parent)


def named(folder):
    """The flows of a folder, by what reports call them."""
    return {next(yaml.safe_load_all(path.read_text())).get("name", path.stem): path for path in sorted(folder.glob("*.yaml"))}


def changes(name):
    return name.split(".")[0] in CHANGES or name == "selector.point"


def of_effect(effect, commands):
    """What an effect proves: what was taken out of its flow, and what says which effect that has."""
    for wanted in effect["proves"]:
        yield "selector.point" if wanted == "tapOn.point" else wanted.replace("tapOn.", "tap.") if wanted.startswith("tapOn.") else wanted
        name = wanted.split(".")[0]
        for command in commands:
            if command == name or isinstance(command, dict) and name in command:
                yield from (used for used in of_commands([command], HERE) if used.split(".")[0] in CHANGES and used not in QUIET)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--workspaces", type=Path, required=True)
    parser.add_argument("results", nargs="+", type=Path, help="what measure.py and effects.py wrote")
    options = parser.parse_args()
    passed, same, on_purpose = ({platform: set() for platform in FOLDERS} for _ in range(3))
    named_effects = {(on, effect["name"]): effect for effect in yaml.safe_load((HERE / "effects/effects.yaml").read_text()) for on in effect["platforms"]}
    for result in options.results:
        result = json.loads(result.read_text())
        platform = result["platform"]
        if "effects" in result:
            for way in result.get("both ways", []):
                if not way["wrong"]:
                    (same if way.get("is alike", True) else on_purpose)[platform].update(name for name in way["proves"] if not changes(name))
            for effect in result["effects"]:
                known = named_effects.get((platform, effect["name"]))
                if known and not effect["wrong"]:
                    if "on purpose" in known:
                        on_purpose[platform].update(known["proves"])
                    else:
                        same[platform].update(name for name in of_effect(known, known["commands"]) if changes(name))
            continue
        runs = [run for run in result["runs"] if run["round"] > 0]
        for group in {run["group"] for run in runs}:
            theirs = options.workspaces / ("web" if platform == "web" else "wikipedia")
            flows = named(HERE / FOLDERS[platform] if group == "conformance flows" else theirs)
            of = [run["flows"] for run in runs if run["group"] == group]
            both = {run["tool"] for run in runs if run["group"] == group} == {"Maestro", "EveryTest"}
            for name, path in flows.items():
                if both and not name.startswith("fails-") and all(name in run and run[name]["passed"] for run in of):
                    passed[platform].update(of_flow(path))
    unknown = sorted(set().union(*NOT_THERE.values(), *passed.values(), *same.values(), *on_purpose.values()) - set(KNOWN))
    if unknown:
        raise SystemExit(f"not in the list: {', '.join(unknown)}")

    def state(platform, name):
        if name in on_purpose[platform]:
            return "different on purpose"
        if name in same[platform]:
            return "same effect"
        if name in NOT_THERE[platform]:
            return "does not exist there"
        return "open, passes in both" if name in passed[platform] else "open"

    print(f"Of {len(KNOWN)} commands and options:\n")
    print("| | same effect | different on purpose | does not exist there | open |\n| --- | --- | --- | --- | --- |")
    for platform in FOLDERS:
        states = [state(platform, name) for name in KNOWN]
        counts = [states.count(each) for each in ("same effect", "different on purpose", "does not exist there")]
        print(f"| {platform} | {' | '.join(map(str, counts))} | {len(states) - sum(counts)} |")
    print("\n| command or option | Android | iPhone | web | |\n| --- | --- | --- | --- | --- |")
    for name in KNOWN:
        print(f"| `{name}` | {' | '.join(state(platform, name) for platform in FOLDERS)} | {NOTES.get(name, '')} |")


if __name__ == "__main__":
    main()
