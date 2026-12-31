# Prints one run as lines of time, and what each kind of time costs in the median of all runs, by the step it is in.
import json, sys, collections, statistics
runs = []
for name in sys.argv[1:]:
    events = [e for e in json.load(open(name))["traceEvents"] if e["ph"] == "X"]
    tests = [e for e in events if e["cat"] == "test"]
    steps = [e for e in events if e["cat"] not in ("test", "phase")]
    phases = [e for e in events if e["cat"] == "phase"]
    if not tests: sys.exit("no test in " + name)
    total = collections.Counter()
    lines = []
    for test in tests:
        begin, end = test["ts"], test["ts"] + test["dur"]
        inside = lambda e: begin <= e["ts"] < end
        lines.append(f'== {test["name"]} {test["dur"]/1000:.0f} ms')
        for phase in filter(inside, phases):
            middle = phase["ts"] + phase["dur"] / 2
            around = [s for s in steps if s["ts"] <= middle <= s["ts"] + s["dur"]]
            step = min(around, key=lambda s: s["dur"])["name"] if around else "between"
            detail = phase["args"].get("detail") or ""
            total[(phase["name"], detail[:40], step[:60])] += phase["dur"] / 1000
            lines.append(f'  {(phase["ts"]-begin)/1000:7.1f} {phase["dur"]/1000:6.1f}  {phase["name"]:10} {detail[:40]:40} {step[:70]}')
    runs.append((total, lines))
print("\n".join(runs[-1][1]))
print("MEDIAN OF", len(runs), "RUNS, all tests together")
keys = set().union(*(total for total, _ in runs))
rows = sorted(((statistics.median(total[key] for total, _ in runs), key) for key in keys), reverse=True)
for ms, (kind, detail, step) in rows[:70]: print(f"{ms:7.1f}  {kind:10} {detail:40} {step}")
