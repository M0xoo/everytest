"""Times the same Playwright suite under several runners, taking turns, on wall-clock time.

usage: compare.py <folder made by prepare.sh> <everytest binary> [rounds]

Warm tools get ready for the next run in the background after a run has ended. Every measured run starts after a pause, so
that no tool pays for what the one before it left behind. "right after" repeats a run at once: there a tool pays for its own.
"""
import http.server, json, os, pathlib, re, statistics, subprocess, sys, threading, time

root, everytest, rounds = sys.argv[1], sys.argv[2], int(sys.argv[3]) if len(sys.argv) > 3 else 5


class Quiet(http.server.SimpleHTTPRequestHandler):
    def __init__(self, *arguments):
        super().__init__(*arguments, directory=pathlib.Path(__file__).parent / "todomvc" / "app")

    def log_message(self, *arguments):
        pass


server = http.server.ThreadingHTTPServer(("127.0.0.1", 4199), Quiet)
threading.Thread(target=server.serve_forever, daemon=True).start()

# Both warm modes switch themselves off in CI.
environment = {name: value for name, value in os.environ.items() if name not in ("CI", "GITHUB_ACTIONS")}
theirs = ["node_modules/.bin/playwright", "test"]
tools = {
    "playwright": ("playwright", theirs, {}),
    "flashwright cold": ("flashwright", theirs, {"FLASHWRIGHT_SESSION": "0"}),
    "flashwright cold, strict": ("flashwright", theirs, {"FLASHWRIGHT_SESSION": "0", "FLASHWRIGHT_ISOLATION": "strict"}),
    "flashwright warm, strict": ("flashwright-strict", theirs, {"FLASHWRIGHT_ISOLATION": "strict"}),
    "flashwright warm": ("flashwright", theirs, {}),
    "everytest cold": ("everytest", [everytest, "check", "--no-session"], {}),
    "everytest cold, in Node": ("everytest", [everytest, "check", "--no-session"], {"EVERYTEST_RUNTIME": "node"}),
    "everytest warm": ("everytest", [everytest, "check"], {}),
    "everytest cold, isolate: false": ("everytest", [everytest, "check", "--no-session", "--isolate", "false"], {}),
    "everytest warm, isolate: false": ("everytest", [everytest, "check", "--isolate", "false"], {}),
}
cases = {
    "suite, 4 workers": (["-j", "4"], 24),
    "suite, 1 worker": (["-j", "1"], 24),
    "one test": (["-j", "1", "tests/adding-todos/should-add-single-todo.spec.ts"], 1),
}


def measure(tool, folder, command, env, case, expected):
    started = time.perf_counter()
    done = subprocess.run(command, cwd=f"{root}/{folder}", env={**environment, **env}, capture_output=True, text=True, timeout=60)
    elapsed = time.perf_counter() - started
    passed = re.search(r"(\d+) passed", done.stdout)
    if done.returncode or not passed or int(passed[1]) != expected:
        sys.exit(f"{tool} did not pass {case}:\n{done.stdout[-2000:]}{done.stderr[-2000:]}")
    return elapsed


PAUSE = 1.0
AGAIN = "one test, right after the last"
times = {case: {tool: [] for tool in tools} for case in [*cases, AGAIN]}
for round in range(rounds + 1):
    for case, (arguments, expected) in cases.items():
        order = list(tools.items())
        for tool, (folder, command, env) in order[round % len(order):] + order[:round % len(order)]:
            time.sleep(PAUSE)
            elapsed = measure(tool, folder, [*command, "-c", "bench.config.ts", *arguments], env, case, expected)
            if round:  # the first round fills caches and starts warm sessions
                times[case][tool].append(elapsed)
            if case == "one test":
                elapsed = measure(tool, folder, [*command, "-c", "bench.config.ts", *arguments], env, case, expected)
                if round:
                    times[AGAIN][tool].append(elapsed)
for folder in {folder for folder, _, _ in tools.values()}:
    subprocess.run([everytest, "stop"], cwd=f"{root}/{folder}", capture_output=True)
print(f"{os.cpu_count()} processors, load average", *(f"{value:.1f}" for value in os.getloadavg()))
for case, results in times.items():
    print(f"\n| {case} | median | range | vs Playwright |\n|---|---|---|---|")
    base = statistics.median(results["playwright"])
    for tool, values in results.items():
        middle = statistics.median(values)
        print(f"| {tool} | {middle:.2f} s | {min(values):.2f}–{max(values):.2f} | {base / middle:.1f}x |")
json.dump(times, open(f"{root}/times.json", "w"))
