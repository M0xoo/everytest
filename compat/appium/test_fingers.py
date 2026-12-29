"""A finger on the sensor of an emulator, which first has to know one: with a session of its own, as only one tool at a time can look at the screen."""

import re
import time

import pytest

from conftest import SHOP, adb, connect, doing

PIN = "1111"


def knows_a_finger():
    return bool(re.search(r'"count":[1-9]', adb("shell", "dumpsys fingerprint")))


def screen():
    adb("shell", "uiautomator dump /data/local/tmp/screen.xml")
    return adb("shell", "cat /data/local/tmp/screen.xml")


@pytest.fixture(scope="module")
def finger():
    """Goes through the settings of the phone as a person does, with finger 1."""
    adb("shell", f"input keyevent 224; wm dismiss-keyguard; locksettings set-pin {PIN}")
    adb("shell", "am start -W -a android.settings.FINGERPRINT_ENROLL")
    for _ in range(60):
        if knows_a_finger():
            break
        seen = screen()
        buttons = re.findall(r'text="(I agree|Agree|More|Next|Start|Continue|OK)"[^>]*bounds="\[(\d+),(\d+)\]\[(\d+),(\d+)\]"', seen)
        if "com.android.settings:id/password_entry" in seen:
            adb("shell", f"input text {PIN}; input keyevent 66")
        elif buttons:
            _, left, top, right, bottom = buttons[-1]
            adb("shell", f"input tap {(int(left) + int(right)) // 2} {(int(top) + int(bottom)) // 2}")
        else:
            adb("emu", "finger", "touch", "1")
            time.sleep(0.3)
            adb("emu", "finger", "remove")
        time.sleep(0.7)
    said = f"{knows_a_finger()}: {re.findall(r'text=.([^>]+?). resource-id=.([^ ]*).', screen())}"
    adb("shell", "input keyevent 3")
    try:
        assert knows_a_finger(), f"the phone did not learn a finger, and shows {said[:1500]}"
        yield
    finally:
        # A phone that asks for a PIN is another one for the tests that follow.
        adb("shell", f"locksettings clear --old {PIN}; input keyevent 224; wm dismiss-keyguard")


@pytest.mark.parametrize("which", ["known", "unknown"])
def test_effect_of_a_finger(finger, outside, tell, which):
    driver = connect(**{"appium:appPackage": SHOP, "appium:appActivity": ".Main", "appium:noReset": True})
    try:
        for time_ in ["first", "second"]:
            adb("shell", f"am force-stop {SHOP}; am start -W -n {SHOP}/.Finger")
            before = outside.settled()
            outside.begin()
            with doing():
                driver.execute_script("mobile: fingerprint", {"fingerprintId": 1 if which == "known" else 7})
            tell(**{time_: outside.settled(), f"before the {time_}": {**before, "log": []}})
            adb("emu", "finger", "remove")
    finally:
        driver.quit()
