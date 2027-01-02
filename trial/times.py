"""Compares runs in a machine with runs in a folder on the same computer, in turns: times.py <everytest>"""
import json, os, re, statistics, subprocess, sys, time
from pathlib import Path

everytest = sys.argv[1]
os.chdir(Path(__file__).parent / "times")
shop = open("../shop/everytest.yml").read()
setup = shop[shop.index("  setup:"):shop.index("  app:")]
app = '  app: { run: node server.mjs, ready: "http://127.0.0.1:{port}" }\n  env: { SHOP: "{app.url}" }\n'
# As many processors as the folder has, so that only the machine itself makes the difference.
machine = f"  machine: {{ plugin: vm, processors: {os.cpu_count()}, memory: 6144 }}\n" + setup
ways = {"machine": machine, "folder": ""}
kinds = {
    "nothing, no app": ("env: { A: b }\n", "nothing.spec"),
    "nothing": (None, "nothing.spec"),
    "one page": (None, "page.spec"),
    "100 pages": (None, "many.spec"),
}


def check(way, kind):
    """The whole command, what EveryTest says the run took, and when each line came, in ms."""
    own, spec = kinds[kind]
    Path("everytest.yml").write_text("sandbox:\n" + ways[way] + ("  " + own if own else app))
    began = time.perf_counter()
    process = subprocess.Popen([everytest, "check", spec], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    lines = [(round((time.perf_counter() - began) * 1000), line.rstrip()) for line in process.stdout]
    ended = process.wait()
    whole = (time.perf_counter() - began) * 1000
    passed = [re.search(r"passed \(([\d.]+)s\)", line) for _, line in lines]
    inside = [float(found[1]) * 1000 for found in passed if found]
    if ended or not inside:
        sys.exit("\n".join(line for _, line in lines))
    tests = []

    def visit(suite):
        for spec in suite.get("specs", []):
            tests.extend(result["duration"] for test in spec["tests"] for result in test["results"])
        for inner in suite.get("suites", []):
            visit(inner)

    for suite in json.loads(Path("report.json").read_text())["suites"]:
        visit(suite)
    return whole, inside[0], sum(tests), lines, statistics.median(tests)


for kind in kinds:
    for way in ways:
        check(way, kind)
if "--first" in sys.argv:
    sys.exit()
print(f"{os.cpu_count()} processors, {open('/proc/cpuinfo').read().split('model name')[1].split(chr(10))[0]}")
for kind in kinds:
    found = {way: [] for way in ways}
    for turn in range(6 if kind == "100 pages" else 12):
        for way in list(ways)[:: 1 if turn % 2 else -1]:
            found[way].append(check(way, kind))
    print(f"\n{kind}, median of {len(found['machine'])} (whole command, run, tests; ms)")
    middle = {}
    for way, all in found.items():
        middle[way] = [statistics.median(one[at] for one in all) for at in range(3)]
        print(f"  {way:<8}", *(f"{value:8.0f}" for value in middle[way]), f"   whole from {min(one[0] for one in all):.0f} to {max(one[0] for one in all):.0f}")
    if kind == "one page":
        one_page = {way: value[2] for way, value in middle.items()}
    pairs = [100 * (a[2] / b[2] - 1) for a, b in zip(found["machine"], found["folder"]) if b[2]]
    if kind == "100 pages":
        for way, all in found.items():
            print(f"  the test in the middle, {way}:", *(f"{one[4]:.0f}" for one in all), "ms")
        # What the first test needs for the browser is in both, so it cancels out.
        each = {way: (middle[way][2] - one_page[way]) / 99 for way in ways}
        print("  each further test:", *(f"{way} {value:.1f} ms" for way, value in each.items()), f"  {100 * (each['machine'] / each['folder'] - 1):+.1f} %")
        print("  tests in the machine take longer by, pair by pair:", *(f"{pair:+.1f} %" for pair in pairs), f"  median {statistics.median(pairs):+.1f} %")
    else:
        for way in ways:
            print(f"  lines of the last one, {way}:", *(f"{at} {line.strip()[:50]!r}" for at, line in found[way][-1][3] if line.strip()))
