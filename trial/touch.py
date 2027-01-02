"""Is the start of a run in a machine slow because its kept memory comes piece by piece? touch.py <everytest>"""
import json, os, re, statistics, subprocess, sys, threading, time

everytest = sys.argv[1]
here = os.path.dirname(os.path.abspath(__file__))
source = open(os.path.join(here, "times.py")).read()
sys.argv = [everytest, everytest, "--first"]
space = {"__file__": os.path.join(here, "times.py")}
exec(source[: source.index("\nfor kind in kinds:")], space)
check, ways, machine = space["check"], space["ways"], space["machine"]
files = "$(command -v node) $HOME/.cache/everytest /root/.cache/ms-playwright $HOME/.cache/ms-playwright /usr/lib/x86_64-linux-gnu $HOME/everytest"
step = "    - run: >-\n        {}\n      when: always\n"
ways["reads all first"] = machine + step.format(f"find {files} -type f -print0 2> /dev/null | sort -zu | xargs -0 cat > /dev/null")
ways["waits 3 s first"] = machine + step.format("sleep 3")
over, faults = False, {}


def watch():
    while not over:
        said = subprocess.run(["sudo", "sh", "-c", "grep -H . /sys/kernel/debug/kvm/pf_taken /sys/kernel/debug/kvm/exits"], capture_output=True, text=True).stdout
        for line in said.splitlines():
            path, value = line.rsplit(":", 1)
            name = path.rsplit("/", 1)[1]
            faults[name] = max(faults.get(name, 0), int(value))
        time.sleep(0.2)


def parts():
    each = []

    def visit(suite):
        for spec in suite.get("specs", []):
            each.extend(result["duration"] for test in spec["tests"] for result in test["results"])
        for inner in suite.get("suites", []):
            visit(inner)

    for suite in json.loads(open("report.json").read())["suites"]:
        visit(suite)
    return [each[0]] + [sum(each[at : at + 25]) for at in range(0, 100, 25)]


print(os.cpu_count(), "processors,", open("/proc/cpuinfo").read().split("model name")[1].split("\n")[0], flush=True)
print("huge pages:", open("/sys/kernel/mm/transparent_hugepage/enabled").read().strip(), flush=True)
found = {way: [] for way in ways}
for turn in range(9):
    for way in list(ways)[:: 1 if turn % 2 else -1]:
        over = False
        faults.clear()
        watcher = threading.Thread(target=watch)
        watcher.start()
        whole, inside, tests, lines, middle = check(way, "100 pages")
        over = True
        watcher.join()
        setup = [float(one[1]) for _, line in lines if (one := re.search(r"Set up in ([\d.]+)s", line))]
        # The first one does the setup.
        if turn:
            found[way].append((whole, tests, parts(), dict(faults), setup))
print("\nmedian of", len(found["folder"]), "(ms): whole command, all tests, first test, then 25 tests each")
for way, all in found.items():
    each = [statistics.median(one[2][at] for one in all) for at in range(5)]
    print(f"{way:<16}{statistics.median(one[0] for one in all):7.0f}{statistics.median(one[1] for one in all):7.0f}  ", *(f"{value:6.0f}" for value in each))
    print(f"{'':16} setup {[one[4] for one in all][-1]}, page faults {statistics.median(one[3].get('pf_taken', 0) for one in all):.0f}, exits {statistics.median(one[3].get('exits', 0) for one in all):.0f}")
print("\nagainst the folder in the same turn, %: all tests, then 25 each")
for way, all in found.items():
    more = [statistics.median(100 * (one[2][at] / other[2][at] - 1) for one, other in zip(all, found["folder"])) for at in range(1, 5)]
    every = [100 * (one[1] / other[1] - 1) for one, other in zip(all, found["folder"])]
    print(f"{way:<16}{statistics.median(every):+6.1f}  ", *(f"{value:+6.1f}" for value in more), "   pairs", *(f"{value:+.0f}" for value in every))
