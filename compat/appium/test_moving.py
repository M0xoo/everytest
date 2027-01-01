"""Touching what is still on its way, twice, on a device as it is and on a slow one. The log of the app says what was hit.

Where it was hit is left out, as that is a matter of when.
"""

import contextlib
import os
import subprocess

import pytest
from appium.webdriver.common.appiumby import AppiumBy

from conftest import SHOP, adb, doing

# More than any emulator has processors for.
BUSY = "for i in $(seq 1 $(($(nproc) * 2))); do timeout 300 sh -c 'while :; do : shop-is-busy; done' & done; wait"


@contextlib.contextmanager
def slow():
    busy = subprocess.Popen([os.environ.get("ADB", "adb"), "-s", os.environ["DEVICE"], "shell", BUSY])
    try:
        yield
    finally:
        adb("shell", "pkill -f 'shop-is-bus[y]'")
        busy.kill()
        busy.wait()


def by_id(name):
    return AppiumBy.ID, f"{SHOP}:id/{name}"


def by_text(text):
    return AppiumBy.ANDROID_UIAUTOMATOR, f'new UiSelector().text("{text}")'


def go(driver, *then):
    """Sets it off, and touches at once."""
    driver.find_element(*by_id("next")).click()
    for locator in then:
        driver.find_element(*locator).click()


def found_before(driver):
    pear = driver.find_element(*by_text("Pear"))
    go(driver)
    pear.click()


def pages(driver):
    for _ in range(3):
        driver.find_element(*by_id("next")).click()


# The screen, and what a test does there.
CASES = {
    "a sheet that slides in": ("Moving --es what sheet", lambda driver: go(driver, by_id("add"))),
    "the first row of a list that still loads": ("Moving --es what list", lambda driver: go(driver, by_id("row"))),
    "a row that others push down": ("Moving --es what list", lambda driver: go(driver, by_text("Pear"))),
    "an element found before it is pushed down": ("Moving --es what 'found before'", found_before),
    "a button that is made anew": ("Moving --es what anew", found_before),
    "a screen that another one with the same id replaces": ("Moving --es what screens", lambda driver: go(driver, by_id("add"))),
    "two buttons that change places": ("Moving --es what places", lambda driver: go(driver, by_id("add"))),
    "a button that is off at first": ("Moving --es what off", lambda driver: go(driver, by_id("add"))),
    "the same button on every page": ("Details", pages),
}


@pytest.mark.parametrize("speed", ["usual", "slow"])
@pytest.mark.parametrize("case", CASES)
def test_moving(outside, session, tell, case, speed):
    screen, do = CASES[case]
    for time_ in ["first", "second"]:
        adb("shell", f"am start -W --activity-clear-task -n {SHOP}/.{screen}")
        before = outside.settled()
        outside.begin()
        with slow() if speed == "slow" else contextlib.nullcontext():
            with doing():
                do(session)
            after = outside.settled()
        after["log"] = [line.split(" ")[0] if line.startswith("touched") else line for line in after["log"]]
        tell(**{time_: after, f"before the {time_}": {**before, "log": []}})
