import contextlib
import json
import os
import signal
import subprocess
import time
import urllib.request
import uuid
from pathlib import Path

import pytest
from appium import webdriver
from appium.options.android import UiAutomator2Options
from appium.webdriver.common.appiumby import AppiumBy
from selenium.common.exceptions import WebDriverException
from selenium.webdriver.support.ui import WebDriverWait

# One that hangs is counted as failed, and the others still get their turn.
LONGEST = 240


@pytest.hookimpl(wrapper=True)
def limited(item):
    signal.signal(signal.SIGALRM, lambda *_: pytest.fail(f"took longer than {LONGEST} seconds"))
    signal.alarm(LONGEST)
    try:
        return (yield)
    finally:
        signal.alarm(0)


pytest_runtest_setup = pytest_runtest_call = pytest_runtest_teardown = limited


APP = str(Path(__file__).resolve().parent / "app" / "shop.apk")


SHOP = "org.everytest.shop"
FILE = "/data/local/tmp/everytest-compat.txt"


def adb(*arguments):
    """Asks the device itself, and neither of the servers."""
    done = subprocess.run([os.environ.get("ADB", "adb"), "-s", os.environ["DEVICE"], *arguments], capture_output=True, text=True, timeout=120)
    return done.stdout


STATE = f"""
echo "front $(dumpsys activity activities | grep -m 1 topResumedActivity= | grep -oE '[^ ]+/[^ ]+')"
echo "focus $(dumpsys window | grep -m 1 mCurrentFocus= | sed -E 's/.*[{{][0-9a-f]+ //')"
echo "running $(pidof {SHOP} > /dev/null && echo yes)"
echo "rotation $(dumpsys window displays | grep -m 1 -oE 'mCurrentRotation=[A-Z0-9_]+')"
echo "keyboard $(dumpsys input_method | grep -m 1 -oE 'mInputShown=[a-z]+')"
echo "awake $(dumpsys power | grep -m 1 -oE 'mWakefulness=[A-Za-z]+')"
echo "kept $(run-as {SHOP} cat shared_prefs/Main.xml 2> /dev/null | grep -oE 'value="[0-9]+"')"
echo "installed $(pm path {SHOP} > /dev/null 2>&1 && echo yes)"
echo "camera $(dumpsys package {SHOP} | grep -m 1 -oE 'permission.CAMERA: granted=[a-z]+')"
echo "file $(sha1sum {FILE} 2> /dev/null)"
echo "network $(for name in wifi_on mobile_data airplane_mode_on; do settings get global $name; done | tr '\\n' ' ')"
"""


ONLINE = "cmd connectivity airplane-mode disable; svc wifi enable; svc data enable"


class Outside:
    """What happened to the app and the device, seen from outside of the tool that is tested."""

    def __init__(self, hears_places):
        self.hears_places = hears_places
        self.begin()

    def begin(self):
        self.mark = uuid.uuid4().hex
        adb("shell", f"log -t shop {self.mark}")

    def look(self):
        log = adb("shell", "logcat -d -v raw -s shop:I").split(self.mark)[-1]
        state = dict(line.partition(" ")[::2] for line in adb("shell", STATE).splitlines())
        # The phone tells every app where it is from time to time.
        is_told = lambda line: line.strip() and (self.hears_places or not line.startswith("the place is "))
        return {"log": [line for line in log.splitlines() if is_told(line)], **state}

    def settled(self):
        """The same twice in a row."""
        before = self.look()
        for _ in range(15):
            time.sleep(0.4)
            now = self.look()
            if now == before:
                break
            before = now
        return now

    def fresh(self):
        """The app as it is at its second start, on a device as it was."""
        adb("shell", f"input keyevent 224; wm dismiss-keyguard; cmd statusbar collapse; rm -f {FILE}; settings put system accelerometer_rotation 0; settings put system user_rotation 0")
        adb("shell", ONLINE)
        if not adb("shell", f"pm path {SHOP}").strip():
            adb("install", "-r", APP)
        adb("shell", f"am force-stop {SHOP}; pm clear {SHOP}; pm revoke {SHOP} android.permission.CAMERA; pm grant {SHOP} android.permission.ACCESS_FINE_LOCATION")
        adb("emu", "geo", "fix", "13.4", "52.5")
        for _ in range(2):
            self.restart()
        # The keyboard of the test before may take its time to go, and now and then stays until its app is left.
        for _ in range(5):
            if self.settled()["keyboard"] == "mInputShown=false":
                break
            adb("shell", "input keyevent 3")
            self.restart()

    def restart(self):
        adb("shell", f"am force-stop {SHOP}; am start -W -a android.intent.action.MAIN -c android.intent.category.LAUNCHER -n {SHOP}/.Main")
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


@pytest.fixture
def outside(request):
    seen = Outside("eolocation" in request.node.name)
    seen.fresh()
    yield seen
    adb("shell", "input keyevent 224; wm dismiss-keyguard; cmd statusbar collapse")


def connect(**capabilities):
    options = UiAutomator2Options().load_capabilities({"platformName": "Android", "appium:automationName": "UiAutomator2", "appium:udid": os.environ["DEVICE"], **capabilities})
    return webdriver.Remote(os.environ["SERVER"], options=options)


@pytest.fixture(scope="session", autouse=True)
def used_before():
    """The first session puts Appium's own app in front for a moment, and a phone that has just started may start an app again."""
    Outside(False).fresh()
    connect(**{"appium:appPackage": SHOP, "appium:appActivity": ".Main"}).quit()


@pytest.fixture(scope="session")
def session():
    driver = connect(**{"appium:app": APP, "appium:newCommandTimeout": 300})
    yield driver
    driver.quit()


@pytest.fixture
def driver(session):
    """The app as it starts, in the session that all tests share."""
    session.execute_script("mobile: terminateApp", {"appId": "org.everytest.shop"})
    session.execute_script("mobile: clearApp", {"appId": "org.everytest.shop"})
    session.execute_script("mobile: activateApp", {"appId": "org.everytest.shop"})
    # A server may answer while the app is still on its way.
    starting = WebDriverWait(session, 60, ignored_exceptions=[WebDriverException])
    starting.until(lambda session: session.find_element(AppiumBy.ID, "org.everytest.shop:id/list"))
    return session


@pytest.fixture
def tell(request):
    """Notes what the server said, to compare it with what the other one says."""
    said = {}
    yield lambda **answers: said.update(answers)
    with open(os.environ["SAID"], "a") as file:
        file.write(json.dumps([request.node.name, said], default=str) + "\n")
