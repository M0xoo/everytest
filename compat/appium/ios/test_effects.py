"""Every command that changes something, twice, with its effect read from outside of the server that did it."""

import time

import pytest
from appium.webdriver.common.appiumby import AppiumBy
from selenium.webdriver.remote.command import Command

from conftest import SHOP, UNPREPARED, Outside, doing, simctl


def named(driver, name):
    return driver.find_element(AppiumBy.ACCESSIBILITY_ID, name)


def finger(name, *way):
    """A finger from the middle of an element: each step is (x and y from there, milliseconds to get there)."""

    def do(driver):
        rect = named(driver, name).rect
        x, y = rect["x"] + rect["width"] // 2, rect["y"] + rect["height"] // 2
        steps = [{"type": "pointerMove", "duration": 0, "x": x, "y": y}, {"type": "pointerDown", "button": 0}]
        steps += [{"type": "pointerMove", "duration": takes, "x": x + right, "y": y + down} for right, down, takes in way]
        steps += [{"type": "pointerUp", "button": 0}]
        source = {"type": "pointer", "id": "finger", "parameters": {"pointerType": "touch"}, "actions": steps}
        driver.execute(Command.W3C_ACTIONS, {"actions": [source]})

    return do


def nothing(driver):
    pass


def typed(driver):
    named(driver, "item").send_keys("Milk")


def words(driver):
    named(driver, "item").send_keys("Milk. Two eggs")


def stopped(driver):
    simctl("terminate", SHOP)


def started(driver):
    simctl("launch", SHOP)


def elsewhere(driver):
    simctl("launch", "com.apple.Preferences")
    for _ in range(60):
        if [line for line in Outside().events() if line in ("in front", "behind")][-1:] == ["behind"]:
            return
        time.sleep(0.5)
    pytest.fail(f"{UNPREPARED}: the app does not go behind another")


# What comes before the command, each time, and the command.
COMMANDS = {
    "click": (nothing, lambda driver: named(driver, "add").click()),
    "click a switch": (nothing, lambda driver: named(driver, "urgent").click()),
    "click what has no identifier": (nothing, lambda driver: named(driver, "Without an identifier").click()),
    "click a row": (nothing, lambda driver: named(driver, "Item 3").click()),
    "click by predicate": (nothing, lambda driver: driver.find_element(AppiumBy.IOS_PREDICATE, "label == 'Add'").click()),
    "click by class chain": (nothing, lambda driver: driver.find_element(AppiumBy.IOS_CLASS_CHAIN, "**/XCUIElementTypeCell[2]").click()),
    "leaves alone: click what is off": (nothing, lambda driver: named(driver, "off").click()),
    "send keys": (nothing, lambda driver: named(driver, "item").send_keys("Milk")),
    "send keys without a key for them": (nothing, lambda driver: named(driver, "item").send_keys("Käse 🧀")),
    "send keys and enter": (nothing, lambda driver: named(driver, "item").send_keys("Milk\n")),
    "send keys to a secret field": (nothing, lambda driver: named(driver, "secret").send_keys("pa55 Word")),
    "leaves alone: send keys to a label": (nothing, lambda driver: named(driver, "count").send_keys("Milk")),
    "clear": (typed, lambda driver: named(driver, "item").clear()),
    "clear some words": (words, lambda driver: named(driver, "item").clear()),
    "actions: tap": (nothing, finger("add")),
    "actions: move": (nothing, finger("list", (0, -150, 600), (0, 0, 500))),
    "activate_app": (stopped, lambda driver: driver.activate_app(SHOP)),
    "activate_app behind another": (elsewhere, lambda driver: driver.activate_app(SHOP)),
    "terminate_app": (started, lambda driver: driver.terminate_app(SHOP)),
}


@pytest.mark.parametrize("command", COMMANDS)
def test_effect(outside, session, tell, command):
    prepare, do = COMMANDS[command]
    for time in ["first", "second"]:
        prepare(session)
        before = outside.before()
        with doing():
            do(session)
        after = outside.settled()
        tell(**{time: after, f"before the {time}": before})
