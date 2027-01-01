"""Runs the same tests in EveryTest and in a rival by turns, and prints the medians.
What each run did to the apps has to be the same, as the apps themselves wrote it down; only how far a list was scrolled may differ.
With a command named `the app alone`, which starts and ends the apps as often, it also says what each tool takes itself. WAITS is what
the tests wait for by themselves, in seconds.

    python3 rounds.py ROUNDS OUT NAME=COMMAND...
"""

import json, os, re, statistics, sys, time

import effects

ALONE = "the app alone"
done = {}
rounds, out, commands = int(sys.argv[1]), sys.argv[2], [entry.split("=", 1) for entry in sys.argv[3:]]
LINE = re.compile(r"^\s*(?:([✓✗])\s.*? › ([^›]*?) ([\d.]+m?s)|(pass|fail)\t(\d+)\t([^\t]*).*)$")
seen = []
for number in range(rounds):
    # Whoever is first in one round is last in the next.
    for name, command in commands if number % 2 == 0 else commands[::-1]:
        load, start = os.getloadavg()[0] if hasattr(os, "getloadavg") else 0, time.time()
        said, logs = effects.run(command)
        took, verdicts = time.time() - start, {}
        for line in said.splitlines():
            if found := LINE.match(line):
                mark, title, _, word, _, other = found.groups()
                verdicts[title or other] = "pass" if (mark or word) in ("✓", "pass") else "fail"
        if name != ALONE:
            done.setdefault(name, []).append(effects.summary(logs, places=False))
        seen.append({"round": number + 1, "name": name, "seconds": round(took, 2), "load": round(load, 1), "verdicts": verdicts})
        print(json.dumps(seen[-1], ensure_ascii=False), flush=True)
        with open(out, "w") as file:
            json.dump(seen, file, indent=1, ensure_ascii=False)

medians = {}
for name, _ in commands:
    runs = [run for run in seen if run["name"] == name]
    times = [run["seconds"] for run in runs]
    wrong = sum((title.startswith("must fail")) == (verdict == "pass") for run in runs for title, verdict in run["verdicts"].items())
    medians[name] = statistics.median(times)
    count = sum(len(run["verdicts"]) for run in runs)
    if not count:
        sys.exit(f"{name} ran nothing")
    print(f"{name}: median {statistics.median(times):.2f} s ({min(times):.2f} to {max(times):.2f}), {wrong} of {count} verdicts wrong")

waits = float(os.environ.get("WAITS", 0))
for name in [name for name in medians if name != ALONE and ALONE in medians]:
    print(f"{name}: {medians[name]:.2f} s in total = {medians[ALONE]:.2f} s the app + {waits:.2f} s of waiting + {medians[name] - medians[ALONE] - waits:.2f} s the tool")
wanted = done[commands[-1][0]][0]
wrong = [(name, number + 1, run) for name, runs in done.items() for number, run in enumerate(runs) if run != wanted or not run]
for name, number, run in wrong[:3]:
    print(f"round {number}, {name} did something else to the apps:\n{effects.difference(run, wanted)}")
print(f"{len(wrong)} of {rounds * len(done)} runs did something else" if wrong else "every run did the same to the apps")
sys.exit("NOT PROVEN: no times to compare" if wrong else 0)
