"""Every command that changes something, twice, with its effect read from outside of the server that did it."""

import base64
import itertools
import struct
import time
import zlib

import pytest
from appium.webdriver.common.appiumby import AppiumBy
from selenium.webdriver.common.action_chains import ActionChains
from selenium.webdriver.remote.command import Command
from selenium.webdriver.support import expected_conditions as expected
from selenium.webdriver.support.ui import WebDriverWait

from conftest import APP, FILE, ONLINE, SHOP, adb, doing


def by_id(driver, name):
    return driver.find_element(AppiumBy.ID, f"{SHOP}:id/{name}")


def mobile(name, of=None, **arguments):
    """A `mobile:` command, for an element if there is one."""

    def do(driver):
        driver.execute_script(f"mobile: {name}", {**({"elementId": by_id(driver, of).id} if of else {}), **arguments})

    return do


def center(element):
    rect = element.rect
    return rect["x"] + rect["width"] // 2, rect["y"] + rect["height"] // 2


def pointers(*fingers):
    """Fingers on the pad: each a list of (x and y from its middle, milliseconds to get there)."""

    def do(driver):
        x, y = center(by_id(driver, "pad"))
        sources = []
        for index, (first, *rest) in enumerate(fingers):
            steps = [{"type": "pointerMove", "duration": 0, "x": x + first[0], "y": y + first[1]}, {"type": "pointerDown", "button": 0}]
            steps += [{"type": "pointerMove", "duration": takes, "x": x + right, "y": y + down} for right, down, takes in rest]
            steps += [{"type": "pointerUp", "button": 0}]
            sources.append({"type": "pointer", "id": f"finger{index}", "parameters": {"pointerType": "touch"}, "actions": steps})
        driver.execute(Command.W3C_ACTIONS, {"actions": sources})

    return do


def scroll_to(text):
    selector = f'new UiScrollable(new UiSelector().scrollable(true)).scrollIntoView(new UiSelector().text("{text}"))'
    return lambda driver: driver.find_element(AppiumBy.ANDROID_UIAUTOMATOR, selector)


def scrolls(driver):
    """There and back, as a list that is there already does not move."""
    mobile("scroll", strategy="accessibility id", selector=f"Row {next(ROWS)}")(driver)


def finds_far_away(driver):
    scroll_to(f"Item {next(ITEMS)}")(driver)


ROWS, ITEMS = itertools.cycle([30, 5]), itertools.cycle([30, 5])
PLACES = itertools.cycle([(48.858, 2.294), (40.689, -74.044)])


def travel(driver):
    latitude, longitude = next(PLACES)
    driver.execute_script("mobile: setGeolocation", {"latitude": latitude, "longitude": longitude})


def nothing(driver):
    pass


def typed(driver):
    by_id(driver, "item").send_keys("Milk")


def focused(driver):
    by_id(driver, "item").click()
    for _ in range(20):
        if "true" in adb("shell", "dumpsys input_method | grep -m 1 mInputShown="):
            return
        time.sleep(0.5)


def written(driver):
    typed(driver)
    focused(driver)


def on_another_page(driver):
    """Android shows the keyboard again on the way back if it was there, so it has to be gone and not just on its way."""
    if "Details" in driver.current_activity:
        return
    time.sleep(2)
    if driver.is_keyboard_shown():
        driver.hide_keyboard()
    by_id(driver, "next").click()


def asked(driver):
    by_id(driver, "ask").click()
    WebDriverWait(driver, 20).until(expected.alert_is_present())


def turn(driver):
    driver.orientation = "PORTRAIT" if driver.orientation == "LANDSCAPE" else "LANDSCAPE"


def stopped(driver):
    adb("shell", f"am force-stop {SHOP}")


def removed(driver):
    adb("uninstall", SHOP)


def online(driver):
    adb("shell", ONLINE)
    time.sleep(2)


def offline(driver):
    adb("shell", "svc wifi disable; svc data disable")
    time.sleep(2)


def asleep(driver):
    adb("shell", "input keyevent 223")
    time.sleep(1)


def plain(color):
    """A PNG that is nothing but this color."""
    chunk = lambda name, data: struct.pack(">I", len(data)) + name + data + struct.pack(">I", zlib.crc32(name + data))
    rows = (b"\0" + bytes(color) * 64) * 64
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", 64, 64, 8, 2, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b"")


def seeing(driver):
    adb("shell", f"pm grant {SHOP} android.permission.CAMERA; am start -W -n {SHOP}/.Sight")
    time.sleep(3)


def shows(driver):
    """Puts another color in front of the camera each time."""
    driver.execute_script("mobile: injectEmulatorCameraImage", {"payload": base64.b64encode(plain(next(COLORS))).decode()})
    # The app sees it a few pictures later.
    time.sleep(3)


COLORS = itertools.cycle([(255, 0, 0), (0, 0, 255)])
def and_waits(do):
    """The keyboard that was there before may take its time to come back."""
    return lambda driver: (do(driver), time.sleep(2))


CONTENT = base64.b64encode("Käse\n".encode() * 30_000).decode()

# What comes before the command, each time, and the command.
COMMANDS = {
    "click": (nothing, lambda driver: by_id(driver, "organic").click()),
    "click a button": (nothing, lambda driver: by_id(driver, "add").click()),
    "send keys": (nothing, lambda driver: by_id(driver, "item").send_keys("Milk")),
    "send keys without a key for them": (nothing, lambda driver: by_id(driver, "item").send_keys("Käse 🧀")),
    "send keys and enter": (nothing, lambda driver: by_id(driver, "item").send_keys("Milk\n")),
    "replaceElementValue": (typed, mobile("replaceElementValue", "item", text="Käse")),
    "replaceElementValue and enter": (typed, mobile("replaceElementValue", "item", text="Fig\\n")),
    "clear": (typed, lambda driver: by_id(driver, "item").clear()),
    "actions: keys": (focused, lambda driver: ActionChains(driver).send_keys("Rye").perform()),
    "actions: tap": (nothing, pointers([(0, 0)])),
    "actions: hold": (nothing, pointers([(0, 0), (0, 0, 900)])),
    "actions: move": (nothing, pointers([(0, 40), (0, -40, 400)])),
    "actions: two fingers": (nothing, pointers([(-60, 0), (-60, 0, 200)], [(60, 0), (60, 0, 200)])),
    "tap with the client's helper": (nothing, lambda driver: driver.tap([center(by_id(driver, "pad"))], 900)),
    "swipe with the client's helper": (nothing, lambda driver: driver.swipe(270, 1000, 270, 700, 1500)),
    "clickGesture": (nothing, mobile("clickGesture", "add")),
    "doubleClickGesture": (nothing, mobile("doubleClickGesture", "pad")),
    "longClickGesture": (nothing, mobile("longClickGesture", "pad", duration=1000)),
    "dragGesture": (nothing, mobile("dragGesture", "pad", endX=400, endY=1000)),
    "swipeGesture": (nothing, mobile("swipeGesture", "list", direction="up", percent=0.5)),
    "scrollGesture": (nothing, mobile("scrollGesture", "list", direction="down", percent=0.5)),
    "flingGesture": (nothing, mobile("flingGesture", "list", direction="down")),
    "pinchOpenGesture": (nothing, mobile("pinchOpenGesture", "pad", percent=0.5)),
    "pinchCloseGesture": (nothing, mobile("pinchCloseGesture", "pad", percent=0.5)),
    "scroll": (nothing, scrolls),
    "UiScrollable": (nothing, finds_far_away),
    "press_keycode": (focused, lambda driver: driver.press_keycode(29)),
    "press_keycode with shift": (focused, lambda driver: driver.press_keycode(29, 1)),
    "press_keycode home": (nothing, lambda driver: driver.press_keycode(3)),
    "back": (on_another_page, lambda driver: driver.back()),
    "hide_keyboard": (focused, lambda driver: driver.hide_keyboard()),
    "type": (focused, and_waits(mobile("type", text="Rye"))),
    "type what has no keys": (focused, and_waits(mobile("type", text="süß €1"))),
    "type a line": (focused, and_waits(mobile("type", text="Rye\n"))),
    "performEditorAction": (written, and_waits(mobile("performEditorAction", action="done"))),
    "performEditorAction by number": (focused, and_waits(mobile("performEditorAction", action=3))),
    "injectEmulatorCameraImage": (seeing, shows),
    "accept an alert": (asked, lambda driver: driver.switch_to.alert.accept()),
    "dismiss an alert": (asked, lambda driver: driver.switch_to.alert.dismiss()),
    "activate_app": (stopped, lambda driver: driver.activate_app(SHOP)),
    "activate_app in front": (typed, lambda driver: driver.activate_app(SHOP)),
    "terminate_app": (nothing, lambda driver: driver.terminate_app(SHOP)),
    "clearApp": (nothing, mobile("clearApp", appId=SHOP)),
    "background_app": (nothing, lambda driver: driver.background_app(1)),
    "install_app": (removed, lambda driver: driver.install_app(APP)),
    "remove_app": (nothing, lambda driver: driver.remove_app(SHOP)),
    "startActivity": (nothing, mobile("startActivity", intent=f"{SHOP}/.Details")),
    "deepLink": (nothing, mobile("deepLink", url="shop://milk", package=SHOP)),
    "orientation": (nothing, turn),
    "push_file": (nothing, lambda driver: driver.push_file(FILE, CONTENT)),
    "setGeolocation": (nothing, travel),
    "set_clipboard": (nothing, lambda driver: driver.set_clipboard_text("Milk")),
    "open_notifications": (nothing, lambda driver: driver.open_notifications()),
    "lock": (nothing, lambda driver: driver.lock()),
    "unlock": (asleep, lambda driver: driver.unlock()),
    "setConnectivity off": (online, mobile("setConnectivity", wifi=False, data=False)),
    "setConnectivity on": (offline, mobile("setConnectivity", wifi=True, data=True)),
    "setConnectivity, one of them": (online, mobile("setConnectivity", data=False)),
    "setConnectivity in the air": (online, mobile("setConnectivity", airplaneMode=True)),
    "set_network_connection off": (online, lambda driver: driver.set_network_connection(0)),
    "set_network_connection in the air": (online, lambda driver: driver.set_network_connection(1)),
    "set_network_connection on": (offline, lambda driver: driver.set_network_connection(6)),
    "shell": (nothing, mobile("shell", command="echo", args=["Milk", ">", FILE])),
}


@pytest.mark.parametrize("command", COMMANDS)
def test_effect(outside, session, tell, command):
    prepare, do = COMMANDS[command]
    for time_ in ["first", "second"]:
        prepare(session)
        before = outside.settled()
        outside.begin()
        with doing():
            do(session)
        after = outside.settled()
        tell(**{time_: after, f"before the {time_}": {**before, "log": []}})
