"""What the first input after a start does, on a slow Mac. Not to be merged."""
import json, os, subprocess, sys, time

helper, app, udid = sys.argv[1:4]
bundle = subprocess.check_output(["/usr/libexec/PlistBuddy", "-c", "Print CFBundleIdentifier", f"{app}/Info.plist"], text=True).strip()
frameworks = subprocess.check_output(["xcode-select", "-p"], text=True).strip() + "/Platforms/iPhoneSimulator.platform/Developer"
began = time.time()


def simctl(*arguments):
    return subprocess.run(["xcrun", "simctl", *arguments], capture_output=True, text=True).stdout


process = subprocess.Popen(
    ["xcrun", "simctl", "spawn", udid, helper, f"{frameworks}/Library/Frameworks/XCUIAutomation.framework/XCUIAutomation"],
    stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True,
    env={**os.environ, "SIMCTL_CHILD_DYLD_FRAMEWORK_PATH": f"{frameworks}/Library/Frameworks:{frameworks}/Library/PrivateFrameworks",
         "SIMCTL_CHILD_DYLD_LIBRARY_PATH": f"{frameworks}/usr/lib"})


def ask(**what):
    process.stdin.write(json.dumps(what) + "\n")
    process.stdin.flush()
    said = json.loads(process.stdout.readline())
    if "error" in said:
        print("   error:", said["error"], flush=True)
    return said.get("ok") or {}


def every(element):
    yield element
    for child in element.get("children", []):
        yield from every(child)


def look():
    seen = ask(do="look")
    return seen.get("pid"), list(every(seen.get("root", {})))


def find(elements, **wanted):
    return next((e for e in elements if all(e.get(name) == value for name, value in wanted.items())), None)


def switch(elements):
    known = [e for e in elements if e.get("type") == 40]
    return known[-1] if known else None


def tap(element, held):
    left, top, right, bottom = element["box"]
    ask(do="touch", path=[[(left + right) / 2, (top + bottom) / 2, 0]], held=held)


def picture(name):
    simctl("io", udid, "screenshot", "--type=jpeg", f"probe/pictures/{name}.jpg")


def start(anew=True):
    if anew:
        simctl("uninstall", udid, bundle)
        simctl("install", udid, app)
    pid = int(simctl("launch", "--terminate-running-process", udid, bundle).split(":")[-1])
    launched = time.time()
    while True:
        front, elements = look()
        if front == pid and switch(elements):
            return pid, elements, round(time.time() - launched, 2)


def until(limit, is_there):
    since = time.time()
    while time.time() - since < limit:
        _, elements = look()
        if is_there(elements):
            return round(time.time() - since, 2)
    return None


def is_on(elements):
    return (switch(elements) or {}).get("value") == "1"


def first_tap(name, number, held, delay=0, idle=False):
    _, elements, front = start()
    waited = ask(do="idle") if idle else None
    time.sleep(delay)
    if idle:
        _, elements = look()
    tap(switch(elements), held)
    took = until(5, is_on)
    if took is None:
        picture(f"{name}-{number}-lost")
        _, elements = look()
        tap(switch(elements), held)
        print(f"   a second tap: {until(5, is_on)}", flush=True)
    print(f"{name} #{number}: in front after {front}, idle {waited}, on after {took if took is not None else 'LOST'}", flush=True)
    return took is not None


def link(name, number, idle=False):
    _, _, front = start()
    waited = ask(do="idle") if idle else None
    simctl("openurl", udid, "shopping://list")
    since, said = time.time(), []
    while time.time() - since < 12:
        front_now, elements = look()
        labels = [e["label"] for e in elements if e.get("label")]
        alert = next((e for e in elements if e.get("type") == 7), None)
        state = ("question" if alert else "opened" if "Opened list" in labels else "app" if switch(elements) else f"other {labels[:4]}")
        if not said or said[-1][0] != state:
            said.append((state, round(time.time() - since, 2)))
            if alert:
                time.sleep(0.8)
                buttons = [e for e in every(alert) if e.get("type") == 9]
                tap(buttons[-1], 60)
        if state == "opened":
            break
    is_opened = said[-1][0] == "opened"
    if not is_opened:
        picture(f"{name}-{number}-lost")
    print(f"{name} #{number}: in front after {front}, idle {waited}, {said} {'' if is_opened else 'LOST'}", flush=True)
    return is_opened


def field(name):
    """The first keyboard after a boot, tapped once a second as `fill` does."""
    _, elements, front = start()
    said = []
    since = time.time()
    while time.time() - since < 60:
        _, elements = look()
        text = find(elements, hint="What to buy") or next(e for e in elements if e.get("type") == 49)
        inner = [e for e in every(text) if e.get("focus")] or [e for e in elements if e.get("focus")]
        if inner:
            break
        tap(text, 60)
        said.append(round(time.time() - since, 2))
        picture(f"{name}-{len(said)}")
        until(1, lambda elements: any(e.get("focus") for e in elements))
    print(f"{name}: in front after {front}, taps at {said}, focus after {round(time.time() - since, 2)}, idle {ask(do='idle')}", flush=True)
    picture(f"{name}-end")


os.makedirs("probe/pictures", exist_ok=True)
print("helper:", process.stdout.readline().strip(), "after", round(time.time() - began, 1), flush=True)
field("first-field")
field("second-field")
results = {}
for load in (0, 6):
    busy = [subprocess.Popen(["yes"], stdout=subprocess.DEVNULL) for _ in range(load)]
    until_then = time.time() + 480
    number = 0
    while time.time() < until_then and number < 10:
        number += 1
        for name, act in {
            "tap60": lambda n: first_tap(n, number, 60),
            "tap150": lambda n: first_tap(n, number, 150),
            "tap60-idle": lambda n: first_tap(n, number, 60, idle=True),
            "tap60-after2s": lambda n: first_tap(n, number, 60, delay=2),
            "link": lambda n: link(n, number),
            "link-idle": lambda n: link(n, number, idle=True),
        }.items():
            name = f"{name}-load{load}"
            results.setdefault(name, []).append(act(name))
    _, elements, _ = start()
    ask(do="idle")
    for held in (60, 150):
        kept = []
        for _ in range(15):
            _, elements = look()
            was = is_on(elements)
            tap(switch(elements), held)
            kept.append(until(3, lambda elements: is_on(elements) != was) is not None)
        results[f"running-app-{held}-load{load}"] = kept
    for process_ in busy:
        process_.kill()
print("\n| case | worked |\n| --- | --- |")
for name, worked in results.items():
    print(f"| {name} | {sum(worked)} of {len(worked)} |")
process.kill()
