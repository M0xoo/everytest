"""Measures how long Maestro and EveryTest take for the same flows, on the same phone or browser, and what they say.

    measure.py web --workspaces MAESTRO/e2e/workspaces --maestro PATH --everytest PATH [--rounds 10] [--only TEXT]
    measure.py android --device emulator-5554 --app wikipedia.apk ...
    measure.py ios --device UDID --app Wikipedia.app ...

The tools take turns. The first round warms both up and does not count. A group of flows runs in one process, which is how
Maestro is at its fastest, and "a start for every flow" is what somebody waits for who runs one flow at a time. All that was
measured goes to --output, with the round it is from, after every round. The time of a group is without the flows that the
tools did not agree on, or that did not end as they have to.
"""

import argparse
import json
import os
import platform
import re
import shutil
import statistics
import subprocess
import sys
import tempfile
import time
from pathlib import Path

import compare

HERE = Path(__file__).resolve().parent
TOOLS = {"Maestro": compare.with_maestro, "EveryTest": compare.with_everytest}
FIXTURES = 7357


def groups(options):
    """The flows of every group, and whether each of them gets a process of its own."""
    web, wikipedia = options.workspaces / "web", options.workspaces / "wikipedia"
    if options.platform == "web":
        flows = sorted(web.glob("*.yaml"))
        local = [flow for flow in flows if str(FIXTURES) in flow.read_text()]
        theirs = {"Maestro's web flows, own pages": local, "Maestro's web flows, a public shop": [flow for flow in flows if flow not in local]}
    else:
        local = [wikipedia / f"{options.platform}-flow.yaml", wikipedia / f"{options.platform}-advanced-flow.yaml"]
        theirs = {"Maestro's Wikipedia flows": local}
    known = {"conformance flows": sorted((HERE / compare.FLOWS[options.platform]).glob("*.yaml")), **theirs}
    known = {name: [flow for flow in flows if options.only in flow.stem] for name, flows in known.items()}
    # Maestro only knows that a flow by itself is for the web when it has a `url`.
    single = [flow for flow in local if options.platform != "web" or "\nurl:" in "\n" + flow.read_text()]
    alone = {f"{name}, a start for every flow": single for name, flows in known.items() if flows and flows[0] in local}
    return [(name, flows, False) for name, flows in known.items() if flows] + [(name, flows, True) for name, flows in alone.items() if flows]


def said_by(command):
    done = subprocess.run(command, capture_output=True, text=True, env={**os.environ, "MAESTRO_CLI_NO_ANALYTICS": "1"})
    return (done.stdout or done.stderr).strip().splitlines()[-1:]


def about(options):
    return {
        "platform": options.platform,
        "commit": os.environ.get("GITHUB_SHA") or said_by(["git", "rev-parse", "HEAD"])[0],
        "runner": os.environ.get("ImageOS", platform.platform()) + " " + os.environ.get("ImageVersion", ""),
        "processors": os.cpu_count(),
        "machine": platform.machine(),
        "versions": {"Maestro": said_by([options.maestro, "--version"]), "EveryTest": said_by([options.everytest, "--version"])},
        "rounds": options.rounds,
    }


def install(options):
    if options.app and options.platform == "android":
        subprocess.run(["adb", "-s", options.device, "install", "-r", options.app], check=True, stdout=subprocess.DEVNULL)
    elif options.app:
        subprocess.run(["xcrun", "simctl", "install", options.device, options.app], check=True)


def keep(options, folder, name):
    """The reports of flows that did not end as they have to."""
    kept = options.output.with_suffix("") / name
    kept.mkdir(parents=True, exist_ok=True)
    for report in Path(folder).glob("*.xml"):
        shutil.copy(report, kept)


GALLERY = "--uri content://media/external/images/media"


def in_gallery(options):
    """The pictures that an Android phone knows, which neither tool is asked for."""
    if options.platform != "android":
        return None
    said = subprocess.run(["adb", "-s", options.device, "shell", f"content query {GALLERY} --projection _id"], check=True, capture_output=True, text=True).stdout
    return set(re.findall(r"_id=(\d+)", said))


def forget(options, pictures):
    """Android has 32 names for pictures that are called the same, and takes no more after that."""
    asked = f"content delete {GALLERY} --where '_id in ({','.join(pictures)})'"
    subprocess.run(["adb", "-s", options.device, "shell", asked], check=True, capture_output=True, text=True)


def run_round(options, number):
    runs = []
    for group, flows, alone in groups(options):
        # Where Maestro is the first on a new iPhone, no app there gets dark any more, with either tool.
        order = list(TOOLS)[:: 1 if number % 2 else -1]
        for tool in order:
            took, found, before = 0, {}, in_gallery(options)
            # Maestro only finds the media of a flow in the folder that it is given.
            whole = [flows[0].parent] if not alone and flows == sorted(flows[0].parent.glob("*.yaml")) else flows
            for part in [[flow] for flow in flows] if alone else [whole]:
                with tempfile.TemporaryDirectory() as folder:
                    done, seconds, cases = TOOLS[tool](options, [str(flow) for flow in part], folder)
                    if any((why is None) == name.startswith("fails-") for name, (why, _) in (cases or {}).items()):
                        keep(options, folder, f"{number} {group} {tool}")
                took += seconds
                if cases is None:
                    print(f"{tool} did not run {group}:\n{done.stdout[-1500:]}\n{done.stderr[-1500:]}", file=sys.stderr)
                found |= cases or {}
            flows_said = {name: {"passed": why is None, "why": why, "seconds": time} for name, (why, time) in found.items()}
            runs.append({"round": number, "group": group, "tool": tool, "seconds": round(took, 2), "load": os.getloadavg()[0], "flows": flows_said})
            if before is not None:
                added = in_gallery(options) - before
                runs[-1]["pictures added"] = len(added)
                print(f"{tool} added {len(added)} pictures")
                if added:
                    forget(options, added)
                    if left := in_gallery(options) & added:
                        raise SystemExit(f"the phone still has the pictures {left}")
            print(f"round {number}, {group}, {tool}: {took:.1f}s, {sum(flow['passed'] for flow in flows_said.values())} of {len(flows_said)} pass", flush=True)
    return runs


def verdict(runs, name):
    said = {"missing" if name not in run["flows"] else "passes" if run["flows"][name]["passed"] else "fails" for run in runs}
    return "/".join(sorted(said))


def times(seconds):
    return f"{statistics.median(seconds):.2f} s ({min(seconds):.2f} to {max(seconds):.2f})" if seconds else "-"


def told(known, runs):
    """What the measurements come to, as Markdown."""
    counted = [run for run in runs if run["round"] > 0]
    rounds = len({run["round"] for run in counted})
    lines = [f"### {known['platform']}: median (lowest to highest) of {rounds} rounds", ""]
    lines += [f"{known['versions']['Maestro']} and {known['versions']['EveryTest']}, {known['runner']}, {known['processors']} processors, {known['commit'][:7]}", ""]
    lines += ["| flows | Maestro | EveryTest | times as fast | same verdicts |", "| --- | --- | --- | --- | --- |"]
    details = ["", "| flow | Maestro | EveryTest | |", "| --- | --- | --- | --- |"]
    reasons = []
    for group in dict.fromkeys(run["group"] for run in runs):
        of = {tool: [run for run in counted if (run["group"], run["tool"]) == (group, tool)] for tool in TOOLS}
        names = sorted({name for run in of["Maestro"] + of["EveryTest"] for name in run["flows"]})
        wrong = set()
        for name in names:
            verdicts = [verdict(of[tool], name) for tool in TOOLS]
            meant = "fails" if name.startswith("fails-") else "passes"
            note = "different" if verdicts[0] != verdicts[1] else f"has to be: {meant}" if verdicts[0] != meant else ""
            if note:
                wrong.add(name)
            shown = [f"{said} {times([run['flows'][name]['seconds'] for run in of[tool] if name in run['flows']])}" for tool, said in zip(TOOLS, verdicts)]
            if "a start for every flow" not in group:
                details.append(f"| {name} | {shown[0]} | {shown[1]} | {note} |")
            for tool in TOOLS if note else []:
                for why in sorted({run["flows"][name]["why"] for run in of[tool] if name in run["flows"] and run["flows"][name]["why"]}):
                    reasons.append(f"- {name}, {tool}: {' '.join(why.split())[:300]}")
        whole = [[run["seconds"] - sum(flow["seconds"] for name, flow in run["flows"].items() if name in wrong) for run in of[tool] if run["flows"]] for tool in TOOLS]
        faster = f"{statistics.median(whole[0]) / statistics.median(whole[1]):.1f}" if all(whole) else "-"
        lines.append(f"| {group} ({len(names)}) | {times(whole[0])} | {times(whole[1])} | {faster} | {len(names) - len(wrong)} of {len(names)} |")
    return "\n".join(lines + details + ([""] + list(dict.fromkeys(reasons)) if reasons else []))


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("platform", choices=compare.FLOWS)
    parser.add_argument("--workspaces", type=Path, required=True)
    parser.add_argument("--device")
    parser.add_argument("--app")
    parser.add_argument("--maestro", default="maestro")
    parser.add_argument("--everytest", default="everytest")
    parser.add_argument("--rounds", type=int, default=10)
    parser.add_argument("--only", default="", help="only flows with this in the name of their file")
    parser.add_argument("--output", type=Path, default=Path("maestro.json"))
    options = parser.parse_args()
    known, runs = about(options), []
    install(options)
    servers = [[sys.executable, str(HERE / "server.py"), str(compare.PORT)]]
    fixtures = options.workspaces / "web" / "fixtures"
    servers.append([sys.executable, "-m", "http.server", str(FIXTURES), "--bind", "127.0.0.1", "--directory", str(fixtures)])
    servers = [subprocess.Popen(server, stderr=subprocess.DEVNULL) for server in servers]
    time.sleep(1)
    try:
        for number in range(options.rounds + 1):
            runs += run_round(options, number)
            options.output.write_text(json.dumps({**known, "runs": runs}, indent=1))
    finally:
        for server in servers:
            server.terminate()
    print(told(known, runs))


if __name__ == "__main__":
    main()
