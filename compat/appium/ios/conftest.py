import contextlib
import json
import os
import shutil
import signal
import subprocess
import time
import urllib.request
from pathlib import Path

import pytest
from appium import webdriver
from appium.options.ios import XCUITestOptions
from appium.webdriver.common.appiumby import AppiumBy
from selenium.common.exceptions import WebDriverException
from selenium.webdriver.support.ui import WebDriverWait

# One that hangs is counted as failed, and the others still get their turn. Appium builds what it runs in the simulator at first.
LONGEST = 900
APP = str(Path(__file__).resolve().parent / "build" / "Shop.app")
SHOP = "org.everytest.shop"
# compare.py looks for this.
UNPREPARED = "the preparation failed"


@pytest.hookimpl(wrapper=True)
def limited(item):
    signal.signal(signal.SIGALRM, lambda *_: pytest.fail(f"took longer than {LONGEST} seconds"))
    signal.alarm(LONGEST)
    try:
        return (yield)
    finally:
        signal.alarm(0)


pytest_runtest_setup = pytest_runtest_call = pytest_runtest_teardown = limited


def simctl(command, *arguments):
    """Asks the simulator itself, and neither of the servers."""
    return subprocess.run(["xcrun", "simctl", command, os.environ["DEVICE"], *arguments], capture_output=True, text=True, timeout=120)


def folder():
    """Where the app keeps its files, on the disk of this Mac."""
    found = simctl("get_app_container", SHOP, "data")
    return Path(found.stdout.strip()) if found.returncode == 0 else None


class Outside:
    """What happened to the app, seen from outside of the tool that is tested."""

    def __init__(self):
        self.begin()

    def events(self):
        home = folder()
        file = home and home / "Documents" / "events"
        return file.read_text().splitlines() if file and file.exists() else []

    def begin(self):
        self.seen = self.events()

    def look(self):
        events = self.events()
        # An app that was installed anew begins another file.
        goes_on = events[: len(self.seen)] == self.seen
        return {
            "log": events[len(self.seen) :] if goes_on else ["another file", *events],
            "installed": folder() is not None,
            "running": f"UIKitApplication:{SHOP}[" in simctl("spawn", "launchctl", "list").stdout,
        }

    def settled(self):
        """The same twice in a row."""
        before = self.look()
        for _ in range(15):
            time.sleep(0.6)
            now = self.look()
            if now == before:
                break
            before = now
        return now

    def fresh(self):
        """The app as it is at its first start."""
        simctl("terminate", SHOP)
        home = folder()
        if home is None:
            simctl("install", APP)
        else:
            for name in ("Documents", "Library/Preferences", "Library/Saved Application State"):
                shutil.rmtree(home / name, ignore_errors=True)
            (home / "Documents").mkdir()
        simctl("launch", SHOP)
        for _ in range(60):
            if "in front" in self.events():
                break
            time.sleep(0.5)
        else:
            pytest.fail(f"{UNPREPARED}: the app does not start")
        self.settled()


SWALLOWS = os.environ.get("SWALLOWS") == "1"


@contextlib.contextmanager
def doing():
    """The command that a test is about. In the run that has to be caught, the server says that it did it and does not."""

    def swallow(on):
        if SWALLOWS:
            urllib.request.urlopen(urllib.request.Request(os.environ["SERVER"] + "/swallow", json.dumps(on).encode(), method="POST"))

    swallow(True)
    try:
        yield
    except Exception:
        # Without its effect the client may stumble, which is not what has to be noticed.
        if not SWALLOWS:
            raise
    finally:
        swallow(False)


def connect(**capabilities):
    wanted = {"platformName": "iOS", "appium:automationName": "XCUITest", "appium:udid": os.environ["DEVICE"], "appium:wdaLaunchTimeout": 800_000}
    return webdriver.Remote(os.environ["SERVER"], options=XCUITestOptions().load_capabilities({**wanted, **capabilities}))


@pytest.fixture(scope="session")
def session():
    driver = connect(**{"appium:app": APP, "appium:newCommandTimeout": 300})
    yield driver
    driver.quit()


@pytest.fixture
def outside(session):
    seen = Outside()
    seen.fresh()
    return seen


@pytest.fixture
def driver(session, outside):
    """The app as it starts, in the session that all tests share."""
    # A server may answer while the app is still on its way.
    starting = WebDriverWait(session, 60, ignored_exceptions=[WebDriverException])
    starting.until(lambda session: session.find_element(AppiumBy.ACCESSIBILITY_ID, "list"))
    return session


@pytest.fixture
def tell(request):
    """Notes what the server said, to compare it with what the other one says."""
    said = {}
    yield lambda **answers: said.update(answers)
    with open(os.environ["SAID"], "a") as file:
        file.write(json.dumps([request.node.name, said], default=str) + "\n")
