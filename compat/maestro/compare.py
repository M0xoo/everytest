"""Runs the same flows with Maestro and with EveryTest, on the same phone or on the web, and compares what they say.
Flows named fails-* have to fail in both, all others have to pass in both.

    compare.py --device emulator-5554 [--rounds 5] [--maestro PATH] [--everytest PATH] [FLOW...]
    compare.py --platform ios --device UDID
    compare.py --platform web

With several rounds the tools take turns for every flow, so that whatever else the computer does slows both down.
"""

import argparse
import os
import re
import signal
import statistics
import subprocess
import sys
import tempfile
import time
import xml.etree.ElementTree as xml
from pathlib import Path

HERE = Path(__file__).resolve().parent
PORT = 8791
LONGEST = 3600
FLOWS = {"android": "flows", "ios": "ios", "web": "web"}
VARIABLES = ["-e", "GIVEN=given", "-e", f"PORT={PORT}"]


def cases(report):
    """What a JUnit report says about each flow: why it failed, if it did, and its seconds."""
    found = {}
    for case in xml.parse(report).getroot().iter("testcase"):
        name = re.sub(r"\s+@.*", "", case.get("name").split(" › ")[-1])
        failure = next((part for part in case if part.tag in ("failure", "error")), None)
        why = None if failure is None else (failure.get("message") or failure.text or "").strip()
        found[name] = (why, float(case.get("time")))
    return found


def run(command, folder, env):
    began = time.monotonic()
    process = subprocess.Popen(
        command, cwd=folder, env={**os.environ, **env}, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, start_new_session=True
    )
    try:
        stdout, stderr = process.communicate(timeout=LONGEST)
    except subprocess.TimeoutExpired:
        # With what it started, or that holds the phone while the next one runs.
        os.killpg(process.pid, signal.SIGKILL)
        stdout, stderr = process.communicate()
        stderr += f"\nstopped after {LONGEST} s"
    return subprocess.CompletedProcess(command, process.returncode, stdout, stderr), time.monotonic() - began


def with_maestro(options, flows, folder):
    report = Path(folder, "maestro.xml")
    report.unlink(missing_ok=True)
    env = {"MAESTRO_CLI_NO_ANALYTICS": "1", "MAESTRO_CLI_ANALYSIS_NOTIFICATION_DISABLED": "true"}
    where = ["--platform", "web"] if options.platform == "web" else ["--device", options.device]
    command = [options.maestro, *where, "test", "--format", "junit", "--output", str(report)]
    if options.platform == "web":
        command.append("--headless")
    done, took = run([*command, *VARIABLES, *flows], folder, env)
    return done, took, cases(report) if report.exists() else None


def with_everytest(options, flows, folder):
    report = Path(folder, "everytest.xml")
    report.unlink(missing_ok=True)
    env = {"PLAYWRIGHT_JUNIT_OUTPUT_FILE": str(report), "NO_COLOR": "1"}
    where = ["--platform", options.platform] + (["--device", options.device] if options.device else [])
    command = [options.everytest, "check", "--no-session", *where, "--reporter", "junit"]
    done, took = run([*command, *VARIABLES, *flows], folder, env)
    return done, took, cases(report) if report.exists() else None


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--platform", choices=FLOWS, default="android")
    parser.add_argument("--device")
    parser.add_argument("--rounds", type=int, default=1)
    parser.add_argument("--maestro", default="maestro")
    parser.add_argument("--everytest", default="everytest")
    parser.add_argument("flows", nargs="*")
    options = parser.parse_args()
    if options.platform != "web" and not options.device:
        parser.error("--device is needed for phones")
    is_all = not options.flows
    options.flows = options.flows or [str(HERE / FLOWS[options.platform])]
    tools = {"Maestro": with_maestro, "EveryTest": with_everytest}
    server = subprocess.Popen([sys.executable, str(HERE / "server.py"), str(PORT)])
    differences = 0
    try:
        with tempfile.TemporaryDirectory() as folder:
            times = {tool: {} for tool in tools}
            totals = {tool: [] for tool in tools}
            verdicts = {tool: {} for tool in tools}
            reasons = {}
            for _ in range(options.rounds):
                for flows in [[flow] for flow in options.flows] if options.rounds > 1 else [options.flows]:
                    for tool, check in tools.items():
                        done, took, found = check(options, flows, folder)
                        if found is None:
                            sys.exit(f"{tool} did not run:\n{done.stdout[-2000:]}\n{done.stderr[-2000:]}")
                        totals[tool].append(took)
                        for name, (why, seconds) in found.items():
                            times[tool].setdefault(name, []).append(seconds)
                            verdicts[tool].setdefault(name, set()).add("passes" if why is None else "fails")
                            if why is not None and not name.startswith("fails-"):
                                reasons.setdefault((name, tool), " ".join(why.split())[:300])
            names = sorted(set(verdicts["Maestro"]) | set(verdicts["EveryTest"]))
            print(f"{'flow':32}{'Maestro':>22}{'EveryTest':>22}")
            for name in names:
                said = ["/".join(sorted(verdicts[tool].get(name, {"missing"}))) for tool in tools]
                shown = [f"{verdict} {statistics.median(times[tool].get(name, [0])):7.2f}s" for tool, verdict in zip(tools, said)]
                meant = "fails" if name.startswith("fails-") else "passes"
                wrong = "different" if said[0] != said[1] else f"not {meant}" if said[0] != meant else ""
                differences += bool(wrong)
                print(f"{name[:31]:32}{shown[0]:>22}{shown[1]:>22}{wrong and f'   <- {wrong}'}")
            whole = [f"{sum(totals[tool]) / options.rounds:.1f}s" for tool in tools]
            print(f"{'all commands, with their start':32}{whole[0]:>22}{whole[1]:>22}")
            for (name, tool), why in sorted(reasons.items()):
                print(f"{name}, {tool}: {why}")
            if is_all and options.platform == "android":
                for flow in sorted((HERE / "broken").glob("*.yaml")):
                    refused = [check(options, [str(flow)], folder)[0].returncode != 0 for check in tools.values()]
                    differences += refused[0] != refused[1]
                    print(f"{'broken/' + flow.stem:32}{'refused' if refused[0] else 'runs':>22}{'refused' if refused[1] else 'runs':>22}")
    finally:
        server.terminate()
    print(f"{len(names)} flows, {differences} not as they should be")
    sys.exit(1 if differences else 0)


if __name__ == "__main__":
    main()
