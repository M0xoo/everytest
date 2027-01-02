"""What a session does to the app when it begins and when it ends, seen from outside of the server."""

import pytest

from conftest import APP, SHOP, SWALLOWS, Outside, connect, doing

SESSIONS = {
    "app": {"appium:app": APP},
    "app that keeps its data": {"appium:app": APP, "appium:noReset": True},
    "bundleId": {"appium:bundleId": SHOP},
    "bundleId that keeps its data": {"appium:bundleId": SHOP, "appium:noReset": True},
    "bundleId without a start": {"appium:bundleId": SHOP, "appium:autoLaunch": False},
}
# What these leave as it is. Before the last one ends, its app has been stopped already.
STAYS = {"begin": ["app that keeps its data", "bundleId that keeps its data"], "end": ["app that keeps its data", "bundleId that keeps its data", "bundleId without a start"]}


def sessions(moment, without=()):
    """Their names, as compare.py wants them."""
    return [pytest.param(name, id=f"leaves alone: {name}" if name in STAYS[moment] else name) for name in SESSIONS if name not in without]


@pytest.fixture
def alone():
    seen = Outside()
    seen.fresh()
    return seen


@pytest.mark.parametrize("name", sessions("begin", without=["bundleId without a start"]))
def test_session(alone, tell, name):
    for time in ["first", "second"]:
        before = alone.before()
        with doing():
            driver = connect(**SESSIONS[name])
        after = alone.settled()
        driver.quit()
        tell(**{time: after, f"before the {time}": before})


@pytest.mark.parametrize("name", sessions("end"))
def test_session_that_ends(alone, tell, name):
    for time in ["first", "second"]:
        driver = connect(**SESSIONS[name])
        before = alone.before()
        with doing():
            driver.quit()
        after = alone.settled()
        if SWALLOWS:
            driver.quit()
        tell(**{time: after, f"before the {time}": before})


def test_fails_an_app_that_is_not_there(alone):
    connect(**{"appium:bundleId": f"{SHOP}.nobody"}).quit()
