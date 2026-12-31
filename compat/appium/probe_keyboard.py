"""Not to be merged: when a keyboard that was open as its app was stopped is still told to be there afterwards."""
import argparse, os, re, sys, tempfile, time
from pathlib import Path

parser = argparse.ArgumentParser()
parser.add_argument("--with", dest="tool", choices=["nothing", "Appium", "EveryTest"], required=True)
parser.add_argument("--appium"); parser.add_argument("--everytest"); parser.add_argument("--minutes", type=float, default=25)
parser.add_argument("--out", type=Path, required=True)
options = parser.parse_args()
os.environ.setdefault("DEVICE", "emulator-5554")
os.environ["SERVER"] = "http://127.0.0.1:" + {"nothing": "0", "Appium": "4723", "EveryTest": "4733"}[options.tool]
import compare, conftest
from conftest import APP, SHOP, adb
options.out.mkdir(parents=True, exist_ok=True)
START = f"am start -W -a android.intent.action.MAIN -c android.intent.category.LAUNCHER -n {SHOP}/.Main"
KEYS = "mInputShown|mShowRequested|mImeWindowVis|mCurFocusedWindow=|mCurFocusedWindowClient=|mServedView|mWindowVisible|mDecorViewVisible|mIsInputViewShown|mCurClient=|mCurMethodId"


def shown():
    return "mInputShown=true" in adb("shell", "dumpsys input_method | grep -m 1 mInputShown=")


def on_screen():
    """What the window manager says, whatever the keyboard's own service believes."""
    window = adb("shell", "dumpsys window InputMethod")
    return re.findall(r"(?:isOnScreen|isVisible|mHasSurface)=\w+", window)


def told(when):
    lines = sorted(set(re.sub(r"\s+", " ", line).strip()[:150] for line in adb("shell", f"dumpsys input_method | grep -E '{KEYS}'").splitlines()))
    print(f"    {when}: shown={shown()} window={on_screen()}")
    return lines


def save(name):
    (options.out / f"{name}.input_method.txt").write_text(adb("shell", "dumpsys input_method"))
    (options.out / f"{name}.window.txt").write_text(adb("shell", "dumpsys window"))
    (options.out / f"{name}.log.txt").write_text(adb("shell", "logcat -d -v time -t 1500"))
    adb("shell", "screencap -p /data/local/tmp/probe.png")
    adb("pull", "/data/local/tmp/probe.png", str(options.out / f"{name}.png"))
    adb("shell", "rm /data/local/tmp/probe.png")


REMEDIES = [
    ("10 more seconds", lambda: time.sleep(10)),
    ("home", lambda: adb("shell", "input keyevent 3")),
    ("home and a new start", lambda: adb("shell", f"input keyevent 3; am force-stop {SHOP}; {START}")),
    ("a tap on the field and back", lambda: (tap(), time.sleep(2), adb("shell", "input keyevent 4"))),
    ("the keyboard's own app stopped", lambda: adb("shell", "am force-stop $(settings get secure default_input_method | cut -d/ -f1)")),
]


def tap():
    adb("shell", "uiautomator dump /data/local/tmp/probe.xml > /dev/null") if options.tool == "nothing" and not FIELD else None
    if not FIELD:
        if options.tool == "nothing":
            page = adb("shell", "cat /data/local/tmp/probe.xml; rm /data/local/tmp/probe.xml")
            x, y, right, bottom = map(int, re.search(r'resource-id="org.everytest.shop:id/item"[^>]*bounds="\[(\d+),(\d+)\]\[(\d+),(\d+)\]"', page).groups())
            FIELD.extend([(x + right) // 2, (y + bottom) // 2])
        else:
            box = driver.find_element("id", f"{SHOP}:id/item").rect
            FIELD.extend([int(box["x"] + box["width"] / 2), int(box["y"] + box["height"] / 2)])
    adb("shell", f"input tap {FIELD[0]} {FIELD[1]}")


def opened():
    tap()
    for _ in range(20):
        if shown():
            return True
        time.sleep(0.5)
    return False


FIELD, count, left, cleared = [], {}, {}, {}
folder = Path(tempfile.mkdtemp())
server = driver = None
seen = conftest.Outside(False)
adb("install", "-r", APP)
if options.tool != "nothing":
    server = compare.start(options.tool, options, folder)
    driver = conftest.connect(**{"appium:app": APP, "appium:newCommandTimeout": 3600})
end = time.monotonic() + options.minutes * 60
way = 0
while time.monotonic() < end:
    # The same case, with the keyboard open as the app is stopped, or closed before that.
    arm = ["open", "open", "closed first"][way % 3]
    way += 1
    try:
        seen.fresh()
    except BaseException as error:
        print(f"{way}: could not begin: {str(error)[:200]}")
        adb("shell", "am force-stop $(settings get secure default_input_method | cut -d/ -f1)")
        continue
    if not opened():
        print(f"{way}: no keyboard came up")
        continue
    driver.press_keycode(29) if driver else adb("shell", "input keyevent 29")
    seen.settled()
    if arm == "closed first":
        adb("shell", "input keyevent 4")
        time.sleep(1)
    count[arm] = count.get(arm, 0) + 1
    adb("shell", "logcat -c")
    # As the preparation of the next test does it.
    after = []
    for step in [f"am force-stop {SHOP}; pm clear {SHOP}", f"am force-stop {SHOP}; {START}", f"am force-stop {SHOP}; {START}"]:
        adb("shell", step)
        after.append(shown())
        seen.settled()
        after.append(shown())
    time.sleep(3)
    if not shown():
        print(f"{way}, {arm}: gone, {after}")
        continue
    left[arm] = left.get(arm, 0) + 1
    print(f"{way}, {arm}: STILL THERE, {after}")
    name = f"{options.tool}-{way}"
    save(name)
    print("      " + "\n      ".join(told("as it is")))
    for what, do in REMEDIES:
        do()
        time.sleep(2)
        told(f"after {what}")
        if not shown():
            cleared[what] = cleared.get(what, 0) + 1
            break
    sys.stdout.flush()
print(f"\nWith {options.tool}: runs {count}, still there {left}, gone after {cleared}")
if driver:
    driver.quit()
    server.terminate()
