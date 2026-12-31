# The median time of each moment after the start of the app.
import statistics, collections
starts, now = [], None
for line in open("/tmp/startlog.txt"):
    at, what = line.rstrip().split(" ", 1)
    if what == "spawn": now = {"spawn": float(at)}; starts.append(now)
    elif now is not None: now.setdefault(what, float(at))
if len(starts) < 40: raise SystemExit("only %d starts" % len(starts))
after = collections.defaultdict(list)
for start in starts:
    for what, at in start.items(): after[what].append(at - start["spawn"])
for what, times in sorted(after.items(), key=lambda item: statistics.median(item[1])):
    print(f"{statistics.median(times):7.1f} ms  {what}  ({len(times)} times, {min(times):.0f} to {max(times):.0f})")
