"""What a session does to the app when it begins and when it ends, seen from outside of the server."""

import pytest

from conftest import APP, SHOP, SWALLOWS, Outside, connect, doing

SESSIONS = {
    "app": {"appium:app": APP},
    "app that keeps its data": {"appium:app": APP, "appium:noReset": True},
    "bundleId": {"appium:bundleId": SHOP},
    "bundleId without a start": {"appium:bundleId": SHOP, "appium:autoLaunch": False},
}


@pytest.fixture
def alone():
    seen = Outside()
    seen.fresh()
    return seen


@pytest.mark.parametrize("name", [name for name in SESSIONS if name != "bundleId without a start"])
def test_session(alone, tell, name):
    for time in ["first", "second"]:
        before = alone.settled()
        alone.begin()
        with doing():
            driver = connect(**SESSIONS[name])
        after = alone.settled()
        driver.quit()
        tell(**{time: after, f"before the {time}": {**before, "log": []}})


@pytest.mark.parametrize("name", SESSIONS)
def test_session_that_ends(alone, tell, name):
    for time in ["first", "second"]:
        driver = connect(**SESSIONS[name])
        before = alone.settled()
        alone.begin()
        with doing():
            driver.quit()
        after = alone.settled()
        if SWALLOWS:
            driver.quit()
        tell(**{time: after, f"before the {time}": {**before, "log": []}})


def test_fails_an_app_that_is_not_there(alone):
    connect(**{"appium:bundleId": f"{SHOP}.nobody"}).quit()
