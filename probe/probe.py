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


def box():
    _, elements = look()
    return next((e for e in elements if e.get("type") == 49), None)


def first_field(name):
    """How long looks take, and when the focus and the keyboard come, with no pictures in between."""
    _, elements, front = start()
    since, looks = time.time(), []
    tap(next(e for e in elements if e.get("type") == 49), 150)
    while time.time() - since < 90:
        before = time.time()
        _, elements = look()
        looks.append(round(time.time() - before, 1))
        if any(e.get("focus") for e in elements):
            break
        if len(looks) % 40 == 0:
            tap(next((e for e in elements if e.get("type") == 49), {"box": [0, 0, 1, 1]}), 150)
    print(f"{name}: in front after {front}, focus after {time.time() - since:.1f}, {len(looks)} looks, slowest {max(looks)}", flush=True)


def warm():
    """Opens the keyboard in the settings, which come with the system."""
    since = time.time()
    simctl("launch", "--terminate-running-process", udid, "com.apple.Preferences")
    field = None
    while time.time() - since < 120 and not field:
        _, elements = look()
        field = next((e for e in elements if e.get("type") == 45), None)
    if field:
        tap(field, 150)
        until(90, lambda elements: any(e.get("focus") for e in elements))
    simctl("terminate", udid, "com.apple.Preferences")
    print(f"warmed: {bool(field)}, {time.time() - since:.1f} s", flush=True)


def taps(load):
    start()
    time.sleep(2)
    for held in (60, 80, 100, 120, 150):
        kept = []
        for _ in range(40):
            _, elements = look()
            was = is_on(elements)
            tap(switch(elements), held)
            kept.append(until(1.5, lambda elements: is_on(elements) != was) is not None)
        results[f"{held} ms in a running app, load {load}"] = kept


def fresh_taps(load, times):
    for _ in range(times):
        for held in (60, 100, 150):
            _, elements, _ = start(anew=False)
            was = is_on(elements)
            tap(switch(elements), held)
            results.setdefault(f"{held} ms right after a start, load {load}", []).append(until(2, lambda elements: is_on(elements) != was) is not None)


def question(load, times):
    for number in range(times):
        for held in (60, 150):
            simctl("spawn", udid, "defaults", "delete", "com.apple.launchservices.schemeapproval")
            start(anew=False)
            since = time.time()
            simctl("openurl", udid, "shopping://list")
            said, tapped = [("sent", round(time.time() - since, 2))], None
            while time.time() - since < 15:
                _, elements = look()
                alert = next((e for e in elements if e.get("type") == 7), None)
                state = "question" if alert else "opened" if any(e.get("label") == "Opened list" for e in elements) else "app" if switch(elements) else "other"
                if said[-1][0] != state:
                    said.append((state, round(time.time() - since, 2)))
                if alert and tapped is None:
                    time.sleep(0.8)
                    tapped = time.time()
                    tap([e for e in every(alert) if e.get("type") == 9][-1], held)
                if state == "opened":
                    break
            results.setdefault(f"question answered by {held} ms, load {load}", []).append(said[-1][0] == "opened")
            print(f"question {held} load {load}: {said}", flush=True)
        simctl("spawn", udid, "defaults", "delete", "com.apple.launchservices.schemeapproval")
        simctl("spawn", udid, "defaults", "write", "com.apple.launchservices.schemeapproval",
               "com.apple.CoreSimulator.CoreSimulatorBridge-->shopping", bundle)
        start(anew=False)
        since = time.time()
        simctl("openurl", udid, "shopping://list")
        asked = []

        def is_opened(elements):
            asked.extend(e for e in elements if e.get("type") == 7)
            return any(e.get("label") == "Opened list" for e in elements)

        took = until(10, is_opened)
        results.setdefault(f"approved before, load {load}", []).append(took is not None and not asked)
        print(f"approved load {load}: opened after {took}, asked {bool(asked)}, sent {time.time() - since:.2f}", flush=True)


def erasing(load, times):
    start()
    tap(box(), 150)
    until(30, lambda elements: any(e.get("focus") for e in elements))
    time.sleep(1)
    before = "start"
    ways = {
        "key at once": lambda: ask(do="key", key="a", modifiers=16),
        "key after a look": lambda: (look(), ask(do="key", key="a", modifiers=16)),
        "key after 0.3 s": lambda: (time.sleep(0.3), ask(do="key", key="a", modifiers=16)),
        "key twice": lambda: (ask(do="key", key="a", modifiers=16), ask(do="key", key="a", modifiers=16)),
        "backspaces": lambda: ask(do="type", text="\b" * 6),
    }
    for _ in range(times):
        for way, act in ways.items():
            ask(do="type", text="\b" * 30)
            time.sleep(0.4)
            ask(do="type", text="camera")
            act()
            ask(do="type", text="cam")
            time.sleep(0.8)
            value = (box() or {}).get("value")
            results.setdefault(f"erase, {way}, load {load}", []).append(value == "cam")
            if value != "cam":
                print(f"erase {way} load {load}: {value!r}", flush=True)


def diary():
    folder = simctl("get_app_container", udid, bundle, "data").strip()
    try:
        with open(f"{folder}/Documents/diary") as file:
            return [(float(line.split(" ", 1)[0]), line.strip().split(" ", 1)[1]) for line in file if " " in line]
    except OSError:
        return []


def starts(load, times):
    """Every start in turn with each way to wait, and what the app itself says about the finger."""
    uptime = lambda: time.clock_gettime(time.CLOCK_UPTIME_RAW)

    def same_twice():
        before = None
        while True:
            now = look()
            if now == before:
                return
            before = now

    def elsewhere():
        ask(do="touch", path=[[200, 120, 0]], held=60)

    after = lambda seconds: lambda: time.sleep(seconds)
    ways = {"60 ms at once": (60, lambda: None), "150 ms at once": (150, lambda: None), "250 ms at once": (250, lambda: None),
            "60 ms after 0.5 s": (60, after(0.5)), "60 ms after 1 s": (60, after(1)), "60 ms after 2 s": (60, after(2)),
            "60 ms after another touch": (60, elsewhere), "60 ms on a button": (60, lambda: None)}
    for number in range(times):
        for way, (held, wait) in ways.items():
            _, elements, seen = start(anew=False)
            was = is_on(elements)
            began = uptime()
            wait()
            asked = uptime()
            if "button" in way:
                tap(find(elements, label="Press"), held)
                time.sleep(0.5)
                done = any(said.startswith("pressed") for _, said in diary())
            else:
                tap(switch(elements), held)
                done = until(2, lambda elements: is_on(elements) != was) is not None
            time.sleep(0.1)
            notes = diary()
            first = lambda what: next((at for at, said in notes if said.startswith(what)), None)
            since = lambda at: None if at is None else round((asked - at) * 1000)
            rows.append({"way": way, "load": load, "number": number, "arrived": done, "waited": round((asked - began) * 1000),
                         "since active": since(first("active")), "since frame 1": since(first("frame 1")), "since frame 10": since(first("frame 10")),
                         "touches": [[round((at - asked) * 1000), said] for at, said in notes if said.startswith(("touch", "switched", "pressed", "gestures"))]})
            results.setdefault(f"{way}, load {load}", []).append(done)
            if not done:
                print("lost", json.dumps(rows[-1]), flush=True)


rows = []

results = {}
print("helper:", process.stdout.readline().strip(), "after", round(time.time() - began, 1), flush=True)
start()
time.sleep(5)
for load in (0,):
    busy = [subprocess.Popen(["yes"], stdout=subprocess.DEVNULL) for _ in range(load)]
    try:
        starts(load, 60)
    finally:
        for process_ in busy:
            process_.kill()
        with open("probe/pictures/starts.json", "w") as file:
            json.dump(rows, file)
print("\n| case | worked |\n| --- | --- |")
for name, worked in results.items():
    print(f"| {name} | {sum(worked)} of {len(worked)} |")
process.kill()
