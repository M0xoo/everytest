"""Not to be merged: who opens the keyboard as the app starts, after a case that pressed keys. With nothing but adb."""
import argparse, collections, re, subprocess, sys, time
from pathlib import Path

parser = argparse.ArgumentParser()
parser.add_argument("--minutes", type=float, default=22)
parser.add_argument("--out", type=Path, required=True)
parser.add_argument("--apps", nargs=2, required=True, help="the app as it is, and with stateHidden")
options = parser.parse_args()
options.out.mkdir(parents=True, exist_ok=True)
SHOP = "org.everytest.shop"
START = f"am force-stop {SHOP}; timeout 30 am start -W -a android.intent.action.MAIN -c android.intent.category.LAUNCHER -n {SHOP}/.Main"


def adb(*arguments):
    try:
        return subprocess.run(["adb", "-s", "emulator-5554", *arguments], capture_output=True, text=True, timeout=60).stdout
    except subprocess.TimeoutExpired:
        print("    took too long:", arguments[-1][:80])
        return ""


def shown(told=None):
    return "mInputShown=true" in (told or adb("shell", "dumpsys input_method"))


def look():
    """Whether the keyboard is there, why Android showed or hid it last, and whether the phone is in touch mode."""
    told = adb("shell", "dumpsys input_method")
    reasons = re.findall(r"reason=(\w+)", told[told.find("SoftInputShowHideHistory"):]) if "SoftInputShowHideHistory" in told else []
    touch = re.search(r"mInTouchMode=(\w+)", adb("shell", "dumpsys window; dumpsys input"))
    return shown(told), reasons[-1] if reasons else "?", touch[1] if touch else "?", told


def find_field():
    adb("shell", "uiautomator dump /data/local/tmp/probe.xml")
    page = adb("shell", "cat /data/local/tmp/probe.xml; rm /data/local/tmp/probe.xml")
    x, y, right, bottom = map(int, re.search(r'resource-id="org.everytest.shop:id/item"[^>]*bounds="\[(\d+),(\d+)\]\[(\d+),(\d+)\]"', page).groups())
    return (x + right) // 2, (y + bottom) // 2


end, way, saved = time.monotonic() + options.minutes * 60, 0, set()
counts = collections.Counter()
field = None
while time.monotonic() < end:
    app = way // 8 % 2
    if way % 8 == 0:
        adb("uninstall", SHOP)
        adb("install", options.apps[app])
        adb("shell", START)
        time.sleep(3)
        field = field or find_field()
    arm = f"{'stateHidden' if app else 'as it is'}, last a {'key' if way % 2 else 'touch'}"
    way += 1
    adb("shell", "input tap %d %d" % field)
    for _ in range(20):
        if shown():
            break
        time.sleep(0.3)
    else:
        counts[f"{arm}: no keyboard came up at a tap"] += 1
    adb("shell", "input keyevent 29" if "key" in arm else "input tap %d %d" % field)
    time.sleep(1)
    # As the preparation of the next test does it.
    adb("shell", "input keyevent 224; wm dismiss-keyguard; cmd statusbar collapse")
    adb("shell", f"am force-stop {SHOP}; pm clear {SHOP}")
    seen = []
    for start in ["first", "second"]:
        adb("shell", START)
        time.sleep(2.5)
        there, reason, touch, told = look()
        seen.append((start, there, reason, touch))
        counts[f"{arm}: {start} start, keyboard {'THERE' if there else 'not there'}, {reason}, touch mode {touch}"] += 1
        if (arm, start, there) not in saved:
            saved.add((arm, start, there))
            name = re.sub(r"\W+", "-", f"{arm}-{start}-{there}")
            (options.out / f"{name}.txt").write_text(told + adb("shell", "dumpsys activity top"))
            (options.out / f"{name}.png").write_bytes(subprocess.run(["adb", "-s", "emulator-5554", "exec-out", "screencap", "-p"], capture_output=True, timeout=60).stdout)
    print(way, arm, seen, flush=True)
print("\nCounted:")
for what, count in sorted(counts.items()):
    print(f"{count:4}  {what}")
