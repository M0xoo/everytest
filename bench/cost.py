"""Times two builds of EveryTest on the same suite, taking turns, to see what a change to the engine costs.

usage: cost.py <folder made by prepare.sh> <binary before> <binary after> [rounds]

Each round runs both builds one after the other, and the next round the other way round. What counts is the difference within a
round: a machine that gets slower slows both. The range is where the median lies in 95 of 100 samples drawn from the rounds.
"""
import http.server, os, pathlib, random, re, statistics, subprocess, sys, threading, time

root, before, after, rounds = sys.argv[1], sys.argv[2], sys.argv[3], int(sys.argv[4]) if len(sys.argv) > 4 else 20


class Quiet(http.server.SimpleHTTPRequestHandler):
    def __init__(self, *arguments):
        super().__init__(*arguments, directory=pathlib.Path(__file__).parent / "todomvc" / "app")

    def log_message(self, *arguments):
        pass


server = http.server.ThreadingHTTPServer(("127.0.0.1", 4199), Quiet)
threading.Thread(target=server.serve_forever, daemon=True).start()

environment = {name: value for name, value in os.environ.items() if name not in ("CI", "GITHUB_ACTIONS")}


def measure(everytest, workers):
    time.sleep(0.5)
    command = [everytest, "check", "--no-session", "-c", "bench.config.ts", "-j", workers]
    started = time.perf_counter()
    done = subprocess.run(command, cwd=f"{root}/everytest", env=environment, capture_output=True, text=True, timeout=120)
    elapsed = time.perf_counter() - started
    passed = re.search(r"(\d+) passed", done.stdout)
    if done.returncode or not passed or int(passed[1]) != 24:
        sys.exit(f"{everytest} did not pass:\n{done.stdout[-2000:]}{done.stderr[-2000:]}")
    return elapsed


print(f"{rounds} rounds, 24 tests\n\n| workers | before | after | difference | range |\n|---|---|---|---|---|")
for workers in ("1", "4"):
    pairs = []
    for round in range(rounds + 1):
        if round % 2:
            first = measure(before, workers)
            pair = first, measure(after, workers)
        else:
            second = measure(after, workers)
            pair = measure(before, workers), second
        if round:  # the first round fills caches
            pairs.append(pair)
    changes = [(new / old - 1) * 100 for old, new in pairs]
    medians = sorted(statistics.median(random.choices(changes, k=len(changes))) for _ in range(4000))
    old, new = (statistics.median(times) for times in zip(*pairs))
    print(f"| {workers} | {old:.3f} s | {new:.3f} s | {statistics.median(changes):+.2f} % | {medians[100]:+.2f} to {medians[-101]:+.2f} % |", flush=True)
