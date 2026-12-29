"""What it does to an app that a session begins and ends, read from outside of the server."""

import pytest

from conftest import APP, SHOP, SWALLOWS, adb, connect, doing

APPS = {"appium:appPackage": SHOP, "appium:appActivity": ".Main"}
SESSIONS = {
    "empties the app": APPS,
    "leaves alone: noReset": {**APPS, "appium:noReset": True},
    "noReset of a closed app": {**APPS, "appium:noReset": True},
    "noReset and forceAppLaunch": {**APPS, "appium:noReset": True, "appium:forceAppLaunch": True},
    "dontStopAppOnReset": {**APPS, "appium:dontStopAppOnReset": True},
    "fullReset": {"appium:app": APP, "appium:fullReset": True},
    "autoGrantPermissions": {**APPS, "appium:autoGrantPermissions": True},
    "another activity": {**APPS, "appium:appActivity": ".Details"},
    "autoLaunch off": {**APPS, "appium:autoLaunch": False},
    "leaves alone: without an app": {},
}
ENDS = {
    "shouldTerminateApp": {**APPS, "appium:shouldTerminateApp": True},
    "noReset and shouldTerminateApp": {**APPS, "appium:noReset": True, "appium:shouldTerminateApp": True},
}


def settled(outside):
    seen = outside.settled()
    # When the first place comes is up to the device, long after the app has started.
    seen["log"] = [line for line in seen["log"] if not line.startswith("the place is")]
    return seen


@pytest.mark.parametrize("name", SESSIONS)
def test_session(outside, tell, name):
    for time_ in ["first", "second"]:
        if "closed" in name:
            adb("shell", f"am force-stop {SHOP}")
        before = settled(outside)
        outside.begin()
        with doing():
            driver = connect(**SESSIONS[name])
        try:
            tell(**{f"before the {time_}": {**before, "log": []}, time_: settled(outside)})
        finally:
            driver.quit()
        tell(**{f"after the {time_}": settled(outside)})


@pytest.mark.parametrize("name", ENDS)
def test_session_that_ends(outside, tell, name):
    for time_ in ["first", "second"]:
        driver = connect(**ENDS[name])
        try:
            before = settled(outside)
            outside.begin()
            with doing():
                driver.quit()
            tell(**{f"before the {time_}": {**before, "log": []}, time_: settled(outside)})
        finally:
            if SWALLOWS:
                driver.quit()
