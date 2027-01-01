"""A finger on the sensor of an emulator, which first has to know one: `python test_fingers.py` teaches it, before a server looks at the screen, and leaves a PIN."""

import re
import time

import pytest

from conftest import SHOP, adb, connect, doing

PIN = "1111"


def knows_a_finger():
    return bool(re.search(r'"count":[1-9]', adb("shell", "dumpsys fingerprint")))


def screen():
    adb("shell", "rm -f /data/local/tmp/screen.xml; uiautomator dump /data/local/tmp/screen.xml")
    return adb("shell", "cat /data/local/tmp/screen.xml")


def learn():
    """Goes through the settings of the phone as a person does, with finger 1."""
    adb("shell", f"input keyevent 224; wm dismiss-keyguard; locksettings set-pin {PIN}")
    adb("shell", "am start -W -a android.settings.FINGERPRINT_ENROLL")
    seen = ""
    for _ in range(60):
        if knows_a_finger():
            break
        before, seen = seen, screen()
        nodes = [dict(re.findall(r'([\w-]+)="([^"]*)"', node)) for node in re.findall(r"<node ([^>]*)>", seen)]
        buttons = [
            node["bounds"]
            for node in nodes
            if node["class"].endswith("Button") and node["enabled"] == "true" and not re.search("no thanks|cancel|not now|skip|later", node["text"], re.I)
        ]
        if "com.android.settings:id/password_entry" in seen:
            adb("shell", f"input text {PIN}; input keyevent 66")
        elif buttons:
            if seen == before:
                # It may have to be read to its end first.
                adb("shell", "input swipe 270 900 270 200 200")
            left, top, right, bottom = re.findall(r"\d+", buttons[-1])
            adb("shell", f"input tap {(int(left) + int(right)) // 2} {(int(top) + int(bottom)) // 2}")
        else:
            adb("emu", "finger", "touch", "1")
            time.sleep(0.3)
            adb("emu", "finger", "remove")
        time.sleep(0.7)
    said = [(node["text"][:25], node["class"].split(".")[-1], node["enabled"], node["bounds"]) for node in nodes if node["clickable"] == "true"]
    adb("shell", "input keyevent 3")
    assert knows_a_finger(), f"the phone did not learn a finger, and one can press {said}, in {seen[-600:]}"


@pytest.fixture(scope="module")
def finger():
    assert knows_a_finger(), "teach the phone one first: python test_fingers.py"


@pytest.mark.parametrize("which", ["known", "unknown"])
def test_effect_of_a_finger(finger, outside, tell, which):
    driver = connect(**{"appium:appPackage": SHOP, "appium:appActivity": ".Main", "appium:noReset": True})
    try:
        for time_ in ["first", "second"]:
            adb("shell", f"am force-stop {SHOP}; am start -W -n {SHOP}/.Finger")
            before = outside.settled()
            # The prompt is there before the sensor listens.
            time.sleep(2)
            outside.begin()
            with doing():
                driver.execute_script("mobile: fingerprint", {"fingerprintId": 1 if which == "known" else 7})
            tell(**{time_: outside.settled(), f"before the {time_}": {**before, "log": []}})
            adb("emu", "finger", "remove")
    finally:
        driver.quit()


if __name__ == "__main__":
    learn()
