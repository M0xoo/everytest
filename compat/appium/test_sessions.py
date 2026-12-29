"""What it does to an app that a session begins and ends, read from outside of the server."""

import pytest

from conftest import APP, SHOP, connect, doing

APPS = {"appium:appPackage": SHOP, "appium:appActivity": ".Main"}
SESSIONS = {
    "empties the app": APPS,
    "noReset": {**APPS, "appium:noReset": True},
    "noReset and forceAppLaunch": {**APPS, "appium:noReset": True, "appium:forceAppLaunch": True},
    "noReset and shouldTerminateApp": {**APPS, "appium:noReset": True, "appium:shouldTerminateApp": True},
    "dontStopAppOnReset": {**APPS, "appium:dontStopAppOnReset": True},
    "fullReset": {"appium:app": APP, "appium:fullReset": True},
    "autoGrantPermissions": {**APPS, "appium:autoGrantPermissions": True},
    "another activity": {**APPS, "appium:appActivity": ".Details"},
    "autoLaunch off": {**APPS, "appium:autoLaunch": False},
    "leaves alone: without an app": {},
}


@pytest.mark.parametrize("name", SESSIONS)
def test_session(outside, tell, name):
    for time_ in ["first", "second"]:
        before = outside.settled()
        outside.begin()
        with doing():
            driver = connect(**SESSIONS[name])
        try:
            tell(**{f"before the {time_}": {**before, "log": []}, time_: outside.settled()})
        finally:
            driver.quit()
        tell(**{f"after the {time_}": outside.settled()})
