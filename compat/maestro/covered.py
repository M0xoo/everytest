#!/usr/bin/env python3
"""Which of Maestro's commands and options are proven: used by a flow that passed in both tools, in every round.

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
NOTES = {
    "assertNoDefectsWithAI": CLOUD, "assertWithAI": CLOUD, "assertWithAI.assertion": CLOUD,
    "extractTextWithAI": CLOUD, "extractTextWithAI.query": CLOUD, "extractTextWithAI.outputVariable": CLOUD,
    "startRecording": "differs: records nothing, and says so", "startRecording.path": "differs: records nothing, and says so",
    "stopRecording": "differs: records nothing, and says so",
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


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--workspaces", type=Path, required=True)
    parser.add_argument("results", nargs="+", type=Path)
    options = parser.parse_args()
    proofs = {}
    for result in options.results:
        result = json.loads(result.read_text())
        platform, runs = result["platform"], [run for run in result["runs"] if run["round"] > 0]
        for group in {run["group"] for run in runs}:
            theirs = options.workspaces / ("web" if platform == "web" else "wikipedia")
            flows = named(HERE / FOLDERS[platform] if group == "conformance flows" else theirs)
            of = [run["flows"] for run in runs if run["group"] == group]
            both = {run["tool"] for run in runs if run["group"] == group} == {"Maestro", "EveryTest"}
            for name, path in flows.items():
                if both and not name.startswith("fails-") and all(name in run and run[name]["passed"] for run in of):
                    for used in of_flow(path):
                        proofs.setdefault(used, {}).setdefault(platform, name)
    unknown = sorted(set(proofs) - set(KNOWN))
    if unknown:
        raise SystemExit(f"not in the list: {', '.join(unknown)}")
    works = [name for name in KNOWN if name in proofs and name not in NOTES]
    print(f"{len(works)} of {len(KNOWN)} commands and options are proven ({len(works) / len(KNOWN):.0%})\n")
    print("| command or option | state | Android | iPhone | web |\n| --- | --- | --- | --- | --- |")
    for name in KNOWN:
        state = NOTES.get(name) or ("works" if name in proofs else "not proven")
        print(f"| `{name}` | {state} | {' | '.join(proofs.get(name, {}).get(platform, '') for platform in FOLDERS)} |")


if __name__ == "__main__":
    main()
