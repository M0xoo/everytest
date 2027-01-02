"""Runs the same tests of Appium's client with Appium's server and with EveryTest, and compares what both say.

    compare.py --device emulator-5554 --everytest PATH --appium PATH [--rounds 1] [--tests test_moving.py]
    compare.py --platform ios --device UDID --everytest PATH --appium PATH

A test has to end the same way with both, and to hear the same answers. That does not show that anything happened, so every
command that changes something is also proven by its effect, which is read from outside of both: it is the same each time, and
an EveryTest that says it did it and does nothing is caught. With several rounds the servers take turns.
"""

import argparse
import fnmatch
import http.client
import http.server
import json
import os
import re
import signal
import subprocess
import sys
import tempfile
import threading
import time
import urllib.request
import xml.etree.ElementTree as xml
from pathlib import Path

HERE = Path(__file__).resolve().parent
PORTS = {"Appium": 4723, "EveryTest": 4733}
# How conftest.py says that a test never came to its command.
UNPREPARED = "the preparation failed"


SWALLOWING = 4743
# These come first, as their sessions need the device for themselves.
TESTS = {
    "android": ["test_sessions.py", "test_fingers.py", "test_effects.py", "test_moving.py", "test_web.py", "test_android.py"],
    "ios": ["test_sessions.py", "test_effects.py", "test_reads.py"],
}
WITHOUT_EFFECTS = ("test_android.py", "test_reads.py")
NAMES = {"android": "Android", "ios": "iOS"}
MOVING = "test_moving["
PROVEN_BY_EFFECT = ("test_session[", "test_session_that_ends[", "test_effect[", "test_effect_of_a_finger[", "test_web_effect", MOVING)
# These are right when nothing happens, so a server that does nothing cannot be caught with them.
LEAVES_ALONE = "[leaves alone: "
# These are a keyboard themselves for a moment.
TAKES_KEYBOARD = ("test_effect[type", "test_effect[performEditorAction")
# On iOS, Appium types while the keyboard is still coming up, and sometimes after.
TYPES_ON_IOS = "test_effect[send keys"
READS = ("queryAppState", "isAppInstalled", "isKeyboardShown", "isLocked", "getCurrent", "pullFile")


class Swallowing(http.server.BaseHTTPRequestHandler):
    """Stands before EveryTest, and while it is told to, answers what would change something without doing it."""

    protocol_version = "HTTP/1.1"
    is_on = False

    def answer(self):
        body = self.rfile.read(int(self.headers.get("Content-Length") or 0))
        if self.path == "/swallow":
            Swallowing.is_on = json.loads(body)
            return self.say(200, b"{}")
        asked = json.loads(body) if body else {}
        if self.is_on and self.command == "DELETE":
            return self.say(200, b'{"value": null}')
        if self.is_on and self.command == "POST":
            if self.path == "/session":
                # A session that leaves the app alone.
                wanted = asked["capabilities"]["alwaysMatch"] | asked["capabilities"]["firstMatch"][0]
                kept = {name: value for name, value in wanted.items() if name in ("platformName", "appium:automationName", "appium:udid")}
                body = json.dumps({"capabilities": {"alwaysMatch": kept, "firstMatch": [{}]}}).encode()
            else:
                is_read = self.path.endswith(("/element", "/elements")) and "UiScrollable" not in str(asked.get("value"))
                is_read = is_read or str(asked.get("script", "")).removeprefix("mobile:").strip().startswith(READS)
                if not is_read:
                    return self.say(200, b'{"value": null}')
        server = http.client.HTTPConnection("127.0.0.1", PORTS["EveryTest"], timeout=300)
        server.request(self.command, self.path, body, {"Content-Type": "application/json"})
        said = server.getresponse()
        self.say(said.status, said.read())

    do_GET = do_POST = do_DELETE = answer

    def say(self, status, body):
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *_):
        pass


def start(name, options, folder):
    command = {
        "Appium": [options.appium, "--address", "127.0.0.1", "--port", str(PORTS[name]), "--log-level", "error", *(["--allow-insecure", "uiautomator2:adb_shell,uiautomator2:chromedriver_autodownload"] if options.platform == "android" else [])],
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


def on_keyboard(name, said):
    """
    What was seen of a command that takes the place of the keyboard. Appium's Shift and its text get to the app on two ways, in any order.
    And now and then Android loses the keyboard in the switch, which EveryTest has to notice and Appium does not.
    """
    said = {key: {**state, "log": sorted(state["log"], key=lambda line: not line.startswith("key 59 "))} for key, state in said.items()}
    if name == "Appium":
        for time in {"first", "second"} & said.keys():
            said[time]["keyboard"] = said[f"before the {time}"]["keyboard"]
    return said


def without_haste(said):
    """What was typed on iOS, as if the keyboard had been there from the first letter."""
    came = lambda state: sorted(state["log"], key=lambda line: line != "keyboard")
    return {key: {**state, "log": came(state)} if "no keyboard" not in state["log"] else state for key, state in said.items()}


def run(name, options, folder, tests, swallows=False):
    report, said = folder / "report.xml", folder / "said.jsonl"
    report.unlink(missing_ok=True)
    said.unlink(missing_ok=True)
    env = {**os.environ, "SERVER": f"http://127.0.0.1:{SWALLOWING if swallows else PORTS[name]}", "SWALLOWS": str(int(swallows)), "DEVICE": options.device, "SAID": str(said)}
    command = [sys.executable, "-m", "pytest", "-v", "-p", "no:cacheprovider", f"--junitxml={report}", "--tb=short", "--confcutdir=.", *tests]
    server = start(name, options, folder)
    began = time.monotonic()
    try:
        with open(folder / "tests.log", "w") as log:
            tests = subprocess.Popen(command, cwd=HERE if options.platform == "android" else HERE / "ios", env=env, stdout=log, stderr=subprocess.STDOUT)
            try:
                tests.wait(2400)
            except subprocess.TimeoutExpired:
                # What has ended by now still counts.
                tests.send_signal(signal.SIGINT)
                tests.wait(300)
    finally:
        server.terminate()
        server.wait(30)
        print(f"{name}{' that does nothing' if swallows else ''}: {(time.monotonic() - began) / 60:.1f} minutes", file=sys.stderr, flush=True)
    if not report.exists():
        raise SystemExit(f"no tests ran with {name}:\n{(folder / 'tests.log').read_text()}\n{(folder / f'{name}.log').read_text()[-20000:]}")
    answers = dict(json.loads(line) for line in said.read_text().splitlines()) if said.exists() else {}
    found = {}
    for case in xml.parse(report).getroot().iter("testcase"):
        if not case.get("name"):
            continue  # it was cut off
        failure = next((child for child in case if child.tag in ("failure", "error")), None)
        lines = re.findall(r"^\w+\.py:\d+", "" if failure is None else failure.text or "", re.MULTILINE)
        found[case.get("name")] = {
            "ends": "passes" if failure is None else "fails",
            "why": "" if failure is None else f"{lines[-1] if lines else ''} " + failure.get("message", "").split("\n")[0][:900],
            "id": f"{case.get('classname')}.py::{case.get('name')}",
            "seconds": float(case.get("time")),
            "said": answers.get(case.get("name"), {}),
        }
        if case.get("name").startswith(TAKES_KEYBOARD):
            found[case.get("name")]["said"] = on_keyboard(name, found[case.get("name")]["said"])
        if options.platform == "ios" and case.get("name").startswith(TYPES_ON_IOS):
            found[case.get("name")]["said"] = without_haste(found[case.get("name")]["said"])
    slowest = sorted(found, key=lambda test: -found[test]["seconds"])[:8]
    print(f"  {len(found)} tests, the slowest: " + ", ".join(f"{test} {found[test]['seconds']:.0f} s" for test in slowest), file=sys.stderr, flush=True)
    return found


def run_all(name, options, folder, tests, swallows=False):
    """One after the other, so that no part takes its time from another."""
    alone = [file for file in tests if file == "test_web.py"]
    groups = [[file for file in tests if file not in alone], alone]
    return {test: found for group in groups if group for test, found in run(name, options, folder, group, swallows).items()}


def parts(key, appium, everytest):
    """Where two answers part, as the beginning of a page source says nothing."""
    told = [json.dumps(answer, ensure_ascii=False) for answer in (appium, everytest)]
    same = len(os.path.commonprefix(told))
    return f"\n    {key}\n" + "\n".join(f"      {name:9} {text[max(0, same - 80):same + (1200 if key != "source" else 30000)]}" for name, text in zip(PORTS, told))


# How far two effects may be apart: tools round to a pixel in their own way, and a list that was flung comes to
# rest a little further on or back each time, also with Appium alone (the same gesture ended at row 7 and at row 10).
APART = {"touched from ": 2, "the list begins with Item ": 3}


def is_same_line(one, other, apart=APART):
    apart = next((most for start, most in apart.items() if one.startswith(start) and other.startswith(start)), 0)
    number = r"-?\d+"
    return re.sub(number, "", one) == re.sub(number, "", other) and all(
        abs(int(mine) - int(yours)) <= apart for mine, yours in zip(re.findall(number, one), re.findall(number, other))
    )


def is_same(one, other, apart=APART):
    """Whether two states are the same, with what was logged on the way."""
    if not (one and other):
        return one == other
    logs = one["log"], other["log"]
    same_rest = {**one, "log": []} == {**other, "log": []}
    return same_rest and len(logs[0]) == len(logs[1]) and all(is_same_line(*lines, apart) for lines in zip(*logs))


def is_nothing(said, time):
    """Whether what is there after a command is what was there before, and nothing was logged."""
    return said.get(time) == said.get(f"before the {time}")


def ways(test, rounds):
    """What each tool did in all rounds: for each moment the different states, and how often there was each."""
    found = {}
    for name in PORTS:
        for key in dict.fromkeys(key for tests in rounds for key in tests[name][test]["said"]):
            states = found.setdefault(key, {}).setdefault(name, [])
            for tests in rounds:
                state = tests[name][test]["said"].get(key)
                known = next((known for known in states if is_same(known[0], state)), None)
                if known:
                    known[1] += 1
                else:
                    states.append([state, 1])
    return found


def varies(test, rounds):
    """Whether Appium alone does not do the same in each round, and EveryTest always does one and the same of the things that it does."""
    found = ways(test, rounds).values()
    is_steady = all(len(did.get("EveryTest", [])) == 1 for did in found)
    is_one_of = lambda did: any(is_same(did["EveryTest"][0][0], state) for state, _ in did.get("Appium", []))
    return is_steady and any(len(did.get("Appium", [])) > 1 for did in found) and all(map(is_one_of, found))


def all_ways(test, rounds):
    """The moments at which not everything was the same, for people to read."""
    parting = {key: did for key, did in ways(test, rounds).items() if len(did) < 2 or max(map(len, did.values())) > 1 or not is_same(did["Appium"][0][0], did["EveryTest"][0][0])}
    return "".join(
        f"\n    {key}, {name}, {count} of {len(rounds)}: {json.dumps(state, ensure_ascii=False)[:1200]}"
        for key, did in parting.items() for name, states in did.items() for state, count in states
    )


def without_leftovers(one, other):
    """Two answers, without the keyboard of an earlier test where the command left it as it was with both."""
    pairs = [(said.get(time), said.get(f"before the {time}")) for said in (one, other) for time in ("first", "second")]
    if not all(after and before and after.get("keyboard") == before.get("keyboard") for after, before in pairs):
        return one, other
    return tuple({key: {**state, "keyboard": None} if isinstance(state, dict) else state for key, state in said.items()} for said in (one, other))


def unproven(test, rounds, swallowed):
    """Why the effect of a command is not proven, or nothing."""
    said = [(name, tests[name][test]["said"]) for tests in rounds for name in tests]
    first = said[0][1]
    for name, other in said:
        mine, yours = without_leftovers(first, other)
        for key in {**first, **other}:
            if not is_same(mine.get(key), yours.get(key)):
                return f"{key}\n    {said[0][0]:9} {json.dumps(first.get(key), ensure_ascii=False)}\n    {name:9} {json.dumps(other.get(key), ensure_ascii=False)}"
    if not first:
        return "nothing was read"
    if LEAVES_ALONE in test:
        is_alone = is_nothing(first, "first") and is_nothing(first, "second")
        return None if is_alone else f"it changes something: {json.dumps(first)}"
    if is_nothing(first, "first"):
        return f"it changes nothing that can be seen: {json.dumps(first.get('first'))}"
    nothing = swallowed.get(test, {}).get("said", {})
    if not nothing:
        return "it did not run with an EveryTest that does nothing"
    if is_same(nothing.get("first"), first.get("first")) or is_same(nothing.get("second"), first.get("second")):
        return "an EveryTest that does nothing is not caught"
    return None


def board(good, platform):
    """Which of the calls that real projects make are proven, by call, by use and by project. `used.json` has a number for each project."""
    used = json.loads((HERE / "used.json").read_text())
    fits = lambda name: [test for test in good if fnmatch.fnmatchcase(test, name.replace("[", "[[]"))]
    for call in used:
        proof = call["proof"] if platform == "android" else call.get("proof on iOS", [])
        call["good"] = bool(proof) and all(fits(name) and all(good[test] for test in fits(name)) for name in proof)
    known = [call for call in used if call.get("only") in (None, NAMES[platform])]
    proven = [call for call in known if call["good"]]
    uses = lambda calls: sum(sum(call["uses"]) for call in calls)
    projects = range(len(used[0]["uses"]))
    whole = [project for project in projects if all(call["good"] for call in known if call["uses"][project])]
    print(f"\nOf the calls in the tests of {len(projects)} projects, proven on {NAMES[platform]}: {len(proven)} of {len(known)}")
    print(f"By use: {uses(proven)} of {uses(known)}")
    print(f"Projects of which every call is proven, apart from those that only the other system has: {len(whole)} of {len(projects)}")
    tell = lambda calls: ", ".join(f"{call['call']} ({sum(count > 0 for count in call['uses'])})" for call in calls)
    print(f"Not proven, and in how many projects: {tell(call for call in known if not call['good'])}")
    print(f"Only on the other system, not looked at here: {tell(call for call in used if call not in known)}")


# What EveryTest does in another way, and why. It is never counted as proven.
OWN_WAY = {
    "test_effect[scrollGesture]": "with Appium the list rolls on by chance when the finger lifts, with EveryTest it stays where the finger left it",
}
# Of a finger that stops at once, as Appium's does, Android guesses that it goes on for up to 8 ms, which is 12 pixels at 1500 a second.
GUESSED = {"touched from ": 12}


def is_caught(test, rounds, swallowed):
    """Whether an EveryTest that says it did it and does nothing leaves something else behind."""
    did, nothing = rounds[0]["EveryTest"][test]["said"], swallowed.get(test, {}).get("said", {})
    return all(nothing.get(time) and not is_same(nothing[time], did.get(time)) for time in ("first", "second"))


def is_own_way(test, rounds):
    """Whether EveryTest does the same each time, and only the row at which the list rests is another one than with Appium."""
    without_rows = lambda state: {**state, "log": [re.sub(r"(?<=begins with Item )\d+|, (long|short)$", "", line) for line in state["log"]]}
    said = [tests[name][test]["said"] for tests in rounds for name in PORTS]
    moments = [[one.get(time) for one in said] for time in ("first", "second")]
    if test not in OWN_WAY or not all(all(states) for states in moments):
        return False
    is_steady = all(len(did.get("EveryTest", [])) == 1 for did in ways(test, rounds).values())
    return is_steady and all(is_same(without_rows(states[0]), without_rows(state), GUESSED) for states in moments for state in states)


def judge(tests, rounds, swallowed):
    """Those with the same verdict but not the same effect, those of which Appium itself has several, and those with a way of their own."""
    of = lambda test: [found for found in rounds if all(test in found[name] for name in PORTS)]
    differing = {test: why for test in tests if (why := unproven(test, of(test), swallowed))}
    own = {test: OWN_WAY[test] for test in tests if is_own_way(test, of(test)) and is_caught(test, of(test), swallowed)}
    unsteady = {test: why for test, why in differing.items() if test not in own and varies(test, of(test)) and is_caught(test, of(test), swallowed)}
    return {test: why for test, why in differing.items() if test not in unsteady and test not in own}, unsteady, own


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--platform", choices=NAMES, default="android")
    parser.add_argument("--device", required=True)
    parser.add_argument("--everytest", required=True)
    parser.add_argument("--appium", required=True)
    parser.add_argument("--rounds", type=int, default=1)
    parser.add_argument("--tests", nargs="+")
    parser.add_argument("--minutes", type=int, default=1000, help="after these it only tells what it has, and looks no further at what differs")
    options = parser.parse_args()
    began = time.monotonic()
    options.tests = options.tests or TESTS[options.platform]
    names = list(PORTS)
    proxy = http.server.ThreadingHTTPServer(("127.0.0.1", SWALLOWING), Swallowing)
    threading.Thread(target=proxy.serve_forever, daemon=True).start()
    with tempfile.TemporaryDirectory() as folder:
        folder = Path(folder)
        for name in names if options.platform == "ios" else []:
            # Without this nearly nothing would be compared, and only after an hour.
            first = run(name, options, folder, ["test_sessions.py::test_session[app]"])["test_session[app]"]
            if first["ends"] != "passes":
                raise SystemExit(f"{name} cannot install and start the app, so nothing is compared: {first['why']}")
        orders = [names if index % 2 == 0 else names[::-1] for index in range(options.rounds)]
        rounds = [{name: run_all(name, options, folder, options.tests) for name in order} for order in orders]
        swallowed = run_all("EveryTest", options, folder, [tests for tests in options.tests if tests not in WITHOUT_EFFECTS], swallows=True)
        # Whether that is Appium's own doing only shows when it does the same thing more often.
        passed = [test for test in rounds[0]["Appium"] if test.startswith(PROVEN_BY_EFFECT) and all(tests[name].get(test, {}).get("ends") == "passes" for tests in rounds for name in names)]
        differing, _, own = judge(passed, rounds, swallowed)
        again = [rounds[0]["Appium"][test]["id"] for test in {**differing, **own}]
        looks = []
        for order in (names, names[::-1], names) if again else []:
            if time.monotonic() - began > options.minutes * 60:
                print(f"No time was left to look at these more than {len(rounds) + len(looks)} times: {', '.join(again)}")
                break
            looks.append({name: run(name, options, folder, again) for name in order})
    everyone = {**{name: rounds + looks for name in names}, "EveryTest that does nothing": [{"EveryTest that does nothing": swallowed}]}
    unprepared = {test: f"with {name}: {found['why']}" for name, runs in everyone.items() for tests in runs for test, found in tests[name].items() if UNPREPARED in found["why"]}
    different, stumbles = {}, {}
    for tests in rounds:
        for test in sorted(set().union(*tests.values()) - unprepared.keys()):
            both = {name: tests[name].get(test) for name in names}
            should = "fails" if test.startswith("test_fails_") else "passes"
            for name, found in both.items():
                if test.startswith(MOVING) and name == "Appium" and found and found["ends"] != should:
                    if both["EveryTest"] and both["EveryTest"]["ends"] == should:
                        stumbles.setdefault(test, found["why"])
                elif found is None or found["ends"] != should:
                    different.setdefault(test, f"with {name} it {found['ends'] + ': ' + found['why'] if found else 'did not run'}")
            if test in different or test.startswith(PROVEN_BY_EFFECT):
                continue
            answers = [both[name]["said"] for name in names]
            keys = [key for key in {**answers[0], **answers[1]} if answers[0].get(key) != answers[1].get(key)]
            if keys:
                different[test] = "".join(parts(key, *(answer.get(key) for answer in answers)) for key in keys)
    known = sorted(set().union(*(tests[name] for tests in rounds for name in names)))
    changing = [test for test in known if test.startswith(PROVEN_BY_EFFECT)]
    others = [test for test in known if test not in changing]
    alone = [test for test in changing if LEAVES_ALONE in test]
    stumbles = {test: why for test, why in stumbles.items() if test not in different}
    compared = [test for test in changing if not any(test in bad for bad in (different, stumbles, unprepared))]
    same_verdict, unsteady, own = judge(compared, rounds + looks, swallowed)
    for title, tests in [
        ("Not decided, as it never came to the command", unprepared),
        ("Different", different),
        ("The same verdict only", same_verdict),
        ("Appium itself fails while the screen moves, and EveryTest does not", stumbles),
        ("Appium itself does not do the same each time, and EveryTest always does the same one of the things it does", unsteady),
        ("EveryTest does it in its own way, which the guide tells", own),
    ]:
        if tests:
            print(f"\n{title}:\n" + "\n".join(f"  {test}: {why}" for test, why in tests.items()))
            if looks and tests in (same_verdict, unsteady, own):
                print("".join(f"\n  {test}, every time:{all_ways(test, [found for found in rounds + looks if all(test in found[name] for name in PORTS)])}" for test in tests))
    changing = [test for test in changing if test not in alone]
    good = lambda tests: len([test for test in tests if not any(test in bad for bad in (different, same_verdict, stumbles, unsteady, own, unprepared))])
    moving = [test for test in changing if test.startswith(MOVING)]
    changing = [test for test in changing if test not in moving]
    print(f"\nTouches while something is still moving, the same effect: {good(moving)} of {len(moving)}")
    print(f"Of the others, Appium itself fails {len(stumbles)}, and does {len(unsteady)} in more than one way")
    print(f"Commands that change something, proven by effect: {good(changing)} of {len(changing)}")
    print(f"Commands that change something, the same verdict only: {len([test for test in same_verdict if test in changing])}")
    print(f"Commands that EveryTest does in its own way: {len(own)}")
    print(f"Commands that have to leave the app alone, and do with both: {good(alone)} of {len(alone)}")
    print(f"Other tests, the same end and the same answers: {len([test for test in others if test not in different and test not in unprepared])} of {len(others)}")
    if unprepared:
        print(f"Not decided, as the preparation failed: {len(unprepared)}")
    if len(options.tests) > 1:
        board({test: not any(test in bad for bad in (different, same_verdict, own, unprepared)) for test in known}, options.platform)
    return 1 if different or same_verdict or unprepared else 0


if __name__ == "__main__":
    sys.exit(main())
