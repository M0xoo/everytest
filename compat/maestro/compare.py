"""Runs the same flows with Maestro and with EveryTest, on the same phone, and compares what they say.

    compare.py --device emulator-5554 [--rounds 5] [--maestro PATH] [--everytest PATH] [FLOW...]

With several rounds the tools take turns for every flow, so that whatever else the computer does slows both down.
"""

import argparse
import os
import re
import statistics
import subprocess
import sys
import tempfile
import time
import xml.etree.ElementTree as xml
from pathlib import Path

HERE = Path(__file__).resolve().parent
PORT = 8791
VARIABLES = ["-e", "GIVEN=given", "-e", f"PORT={PORT}"]


def cases(report):
    """What a JUnit report says about each flow: whether it passed, and its seconds."""
    found = {}
    for case in xml.parse(report).getroot().iter("testcase"):
        name = re.sub(r"\s+@.*", "", case.get("name").split(" › ")[-1])
        passed = case.find("failure") is None and case.find("error") is None
        found[name] = (passed, float(case.get("time")))
    return found


def run(command, folder, env):
    began = time.monotonic()
    done = subprocess.run(command, cwd=folder, env={**os.environ, **env}, capture_output=True, text=True, timeout=1200)
    return done, time.monotonic() - began


def with_maestro(options, flows, folder):
    report = Path(folder, "maestro.xml")
    report.unlink(missing_ok=True)
    env = {"MAESTRO_CLI_NO_ANALYTICS": "1", "MAESTRO_CLI_ANALYSIS_NOTIFICATION_DISABLED": "true"}
    command = [options.maestro, "--device", options.device, "test", "--format", "junit", "--output", str(report)]
    done, took = run([*command, *VARIABLES, *flows], folder, env)
    return done, took, cases(report) if report.exists() else None


def with_everytest(options, flows, folder):
    report = Path(folder, "everytest.xml")
    report.unlink(missing_ok=True)
    env = {"PLAYWRIGHT_JUNIT_OUTPUT_FILE": str(report), "NO_COLOR": "1"}
    command = [options.everytest, "check", "--no-session", "--device", options.device, "--reporter", "junit"]
    done, took = run([*command, *VARIABLES, *flows], folder, env)
    return done, took, cases(report) if report.exists() else None


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--device", required=True)
    parser.add_argument("--rounds", type=int, default=1)
    parser.add_argument("--maestro", default="maestro")
    parser.add_argument("--everytest", default="everytest")
    parser.add_argument("flows", nargs="*", default=[str(HERE / "flows")])
    options = parser.parse_args()
    tools = {"Maestro": with_maestro, "EveryTest": with_everytest}
    server = subprocess.Popen([sys.executable, str(HERE / "server.py"), str(PORT)])
    differences = 0
    try:
        with tempfile.TemporaryDirectory() as folder:
            times = {tool: {} for tool in tools}
            totals = {tool: [] for tool in tools}
            verdicts = {tool: {} for tool in tools}
            for _ in range(options.rounds):
                for flows in [[flow] for flow in options.flows] if options.rounds > 1 else [options.flows]:
                    for tool, check in tools.items():
                        done, took, found = check(options, flows, folder)
                        if found is None:
                            sys.exit(f"{tool} did not run:\n{done.stdout[-2000:]}\n{done.stderr[-2000:]}")
                        totals[tool].append(took)
                        for name, (passed, seconds) in found.items():
                            times[tool].setdefault(name, []).append(seconds)
                            verdicts[tool].setdefault(name, set()).add("passes" if passed else "fails")
            names = sorted(set(verdicts["Maestro"]) | set(verdicts["EveryTest"]))
            print(f"{'flow':32}{'Maestro':>22}{'EveryTest':>22}")
            for name in names:
                said = ["/".join(sorted(verdicts[tool].get(name, {"missing"}))) for tool in tools]
                shown = [f"{verdict} {statistics.median(times[tool].get(name, [0])):7.2f}s" for tool, verdict in zip(tools, said)]
                differences += said[0] != said[1]
                print(f"{name[:31]:32}{shown[0]:>22}{shown[1]:>22}{'' if said[0] == said[1] else '   <- different'}")
            whole = [f"{sum(totals[tool]) / options.rounds:.1f}s" for tool in tools]
            print(f"{'all commands, with their start':32}{whole[0]:>22}{whole[1]:>22}")
            if options.flows == [str(HERE / "flows")]:
                for flow in sorted((HERE / "broken").glob("*.yaml")):
                    refused = [check(options, [str(flow)], folder)[0].returncode != 0 for check in tools.values()]
                    differences += refused[0] != refused[1]
                    print(f"{'broken/' + flow.stem:32}{'refused' if refused[0] else 'runs':>22}{'refused' if refused[1] else 'runs':>22}")
    finally:
        server.terminate()
    print(f"{len(names)} flows, {differences} different")
    sys.exit(1 if differences else 0)


if __name__ == "__main__":
    main()
