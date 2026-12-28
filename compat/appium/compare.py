"""Runs the same tests of Appium's client with Appium's server and with EveryTest, and compares what both say.

    compare.py --device emulator-5554 --everytest PATH --appium PATH [--rounds 1] [--only everytest] [PYTEST ARGUMENT...]

A test has to end the same way with both, and to hear the same answers. With several rounds the servers take turns, and the
time of the tests is compared as well: both servers and their sessions are warm.
"""

import argparse
import json
import os
import statistics
import subprocess
import sys
import tempfile
import time
import urllib.request
import xml.etree.ElementTree as xml
from pathlib import Path

HERE = Path(__file__).resolve().parent
PORTS = {"Appium": 4723, "EveryTest": 4733}


def start(name, options, folder):
    command = {
        "Appium": [options.appium, "--address", "127.0.0.1", "--port", str(PORTS[name]), "--log-level", "error"],
        "EveryTest": [options.everytest, "appium", "--port", str(PORTS[name])],
    }[name]
    server = subprocess.Popen(command, stdout=open(folder / f"{name}.log", "w"), stderr=subprocess.STDOUT)
    for _ in range(120):
        try:
            urllib.request.urlopen(f"http://127.0.0.1:{PORTS[name]}/status", timeout=2)
            return server
        except OSError:
            time.sleep(0.25)
    raise SystemExit(f"{name} did not start:\n" + (folder / f"{name}.log").read_text())


def run(name, options, folder):
    report, said = folder / "report.xml", folder / "said.jsonl"
    report.unlink(missing_ok=True)
    said.unlink(missing_ok=True)
    env = {**os.environ, "SERVER": f"http://127.0.0.1:{PORTS[name]}", "DEVICE": options.device, "SAID": str(said)}
    command = [sys.executable, "-m", "pytest", "-q", "-p", "no:cacheprovider", f"--junitxml={report}", "--tb=short", *options.tests]
    server = start(name, options, folder)
    try:
        done = subprocess.run(command, cwd=HERE, env=env, capture_output=True, text=True, timeout=1500)
    finally:
        server.terminate()
        server.wait(30)
    if not report.exists():
        raise SystemExit(f"no tests ran with {name}:\n{done.stdout}{done.stderr}\n" + (folder / f"{name}.log").read_text())
    answers = dict(json.loads(line) for line in said.read_text().splitlines()) if said.exists() else {}
    found = {}
    for case in xml.parse(report).getroot().iter("testcase"):
        failure = next((child for child in case if child.tag in ("failure", "error")), None)
        found[case.get("name")] = {
            "ends": "passes" if failure is None else "fails",
            "why": "" if failure is None else failure.get("message", "").split("\n")[0][:300],
            "seconds": float(case.get("time")),
            "said": answers.get(case.get("name"), {}),
        }
    return found


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--device", required=True)
    parser.add_argument("--everytest", required=True)
    parser.add_argument("--appium", required=True)
    parser.add_argument("--rounds", type=int, default=1)
    parser.add_argument("--only", choices=PORTS)
    options, options.tests = parser.parse_known_args()
    names = [options.only] if options.only else list(PORTS)
    rounds = []
    with tempfile.TemporaryDirectory() as folder:
        for index in range(options.rounds):
            order = names if index % 2 == 0 else names[::-1]
            rounds.append({name: run(name, options, Path(folder)) for name in order})
    differences = []
    for tests in rounds:
        for test in sorted(set().union(*tests.values())):
            both = {name: tests[name].get(test) for name in names}
            for name, found in both.items():
                should = "fails" if test.startswith("test_fails_") else "passes"
                if found is None or found["ends"] != should:
                    differences.append(f"{test}: with {name} it {found['ends'] + ': ' + found['why'] if found else 'did not run'}")
            if len(names) == 2 and None not in both.values() and both["Appium"]["said"] != both["EveryTest"]["said"]:
                for key in {**both["Appium"]["said"], **both["EveryTest"]["said"]}:
                    answers = [both[name]["said"].get(key) for name in names]
                    if answers[0] != answers[1]:
                        differences.append(f"{test}: {key}\n    Appium    {json.dumps(answers[0])[:1500]}\n    EveryTest {json.dumps(answers[1])[:1500]}")
    differences = list(dict.fromkeys(differences))
    print("\n".join(differences))
    names_of = {line.split(":")[0] for line in differences}
    count = len(set().union(*(tests[name] for tests in rounds for name in names)))
    print(f"\n{count - len(names_of)} of {count} tests are the same")
    for name in names:
        totals = [sum(test["seconds"] for test in tests[name].values()) for tests in rounds]
        print(f"{name:10} {statistics.median(totals):7.1f} s   rounds: {', '.join(f'{total:.1f}' for total in totals)}")
    return 1 if differences else 0


if __name__ == "__main__":
    sys.exit(main())
