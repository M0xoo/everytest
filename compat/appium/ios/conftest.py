import contextlib
import json
import os
import plistlib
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


# The simulator's own files and processes are this Mac's too. To ask simctl for them takes seconds on a busy Mac, and every test looks often.
CONTAINERS = Path.home() / "Library/Developer/CoreSimulator/Devices" / os.environ["DEVICE"] / "data/Containers"


def folder():
    """Where the app keeps its files, on the disk of this Mac."""
    for about in CONTAINERS.glob("Data/Application/*/.com.apple.mobile_container_manager.metadata.plist"):
        with contextlib.suppress(FileNotFoundError):
            if plistlib.loads(about.read_bytes())["MCMMetadataIdentifier"] == SHOP:
                return about.parent
    return None


def process():
    """The number of the process of the app, if it runs."""
    for line in subprocess.run(["ps", "-Axo", "pid=,comm="], capture_output=True, text=True, check=True).stdout.splitlines():
        number, name = line.split(maxsplit=1)
        if f"/{os.environ['DEVICE']}/" in name and name.endswith("/Shop.app/Shop"):
            return number
    return None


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
        self.process = process()
        # It goes with all that the app stored, whose new file may begin like the old one.
        home = folder()
        self.mark = home and home / "Documents" / "mark"
        if self.mark and self.mark.parent.exists():
            self.mark.touch()

    def before(self):
        """What is there before a command, once the app has come to rest. What is seen from here on is of the command."""
        self.settled()
        self.begin()
        return self.look()

    def look(self):
        events, now = self.events(), process()
        is_kept = self.mark is None or self.mark.exists()
        return {
            "log": events[len(self.seen) :] if is_kept else ["another file", *events],
            "installed": folder() is not None,
            "running": now is not None,
            "the same process": now is not None and now == self.process,
        }

    def settled(self):
        """The same twice in a row."""
        before = self.look()
        for _ in range(15):
            time.sleep(1.5)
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
    wanted = {"platformName": "iOS", "appium:automationName": "XCUITest", "appium:udid": os.environ["DEVICE"], "appium:wdaLaunchTimeout": 800_000, "appium:simulatorStartupTimeout": 600_000}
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
