"""What tests do to an app, written as a team would for Appium. Those named `test_fails_…` have to fail everywhere."""

import base64
import re
import time

import pytest
from appium.webdriver.common.appiumby import AppiumBy
from selenium.common.exceptions import WebDriverException
from selenium.webdriver.common.action_chains import ActionChains
from selenium.webdriver.remote.command import Command
from selenium.webdriver.support import expected_conditions as expected
from selenium.webdriver.support.ui import WebDriverWait

from conftest import SHOP, adb

TEXT = "android.widget.TextView"


def by_id(driver, name):
    return driver.find_element(AppiumBy.ID, f"{SHOP}:id/{name}")


def status(driver):
    return by_id(driver, "status").text


def comes(driver, name, text):
    """Waits as tests do, for a screen that is still on its way."""
    waiting = WebDriverWait(driver, 20, ignored_exceptions=[WebDriverException])
    waiting.until(lambda driver: by_id(driver, name).text == text)


def finger(driver, *fingers):
    """Each finger is a list of (x, y, milliseconds to get there); it comes down at the first."""
    sources = []
    for index, (first, *rest) in enumerate(fingers):
        steps = [{"type": "pointerMove", "duration": 0, "x": first[0], "y": first[1]}, {"type": "pointerDown", "button": 0}]
        steps += [{"type": "pointerMove", "duration": takes, "x": x, "y": y} for x, y, takes in rest]
        steps += [{"type": "pointerUp", "button": 0}]
        sources.append({"type": "pointer", "id": f"finger{index}", "parameters": {"pointerType": "touch"}, "actions": steps})
    driver.execute(Command.W3C_ACTIONS, {"actions": sources})


def center(element):
    rect = element.rect
    return rect["x"] + rect["width"] // 2, rect["y"] + rect["height"] // 2


# --- finding ---


def test_finds_by_every_strategy(driver, tell):
    ways = {
        "id": (AppiumBy.ID, f"{SHOP}:id/title"),
        "short id": (AppiumBy.ID, "title"),
        "accessibility id": (AppiumBy.ACCESSIBILITY_ID, "Title of the page"),
        "class": (AppiumBy.CLASS_NAME, "android.widget.EditText"),
        "xpath": (AppiumBy.XPATH, "//android.widget.TextView[@text='Shopping']"),
        "uiautomator": (AppiumBy.ANDROID_UIAUTOMATOR, 'new UiSelector().text("Shopping")'),
    }
    tell(**{name: driver.find_element(*way).text for name, way in ways.items()})


XPATHS = [
    "//android.widget.Button",
    "//android.widget.Button[@text='Add']",
    "//android.widget.Button[contains(@text, 'l')]",
    "//*[@resource-id='org.everytest.shop:id/add']/following-sibling::android.widget.Button[1]",
    "//*[@text='Details']/preceding-sibling::*",
    "//*[@text='Details']/..",
    "(//android.widget.Button)[last()]",
    "//android.widget.ListView/android.widget.TextView[2]",
    "//*[starts-with(@text, 'Item 1')]",
    "//*[@clickable='true' and not(@enabled='false')]",
    "//*[@content-desc='pad' or @text='Slow']",
    "//*[normalize-space(@text)='Item 3']",
    "//android.widget.ListView//*[position()<3]",
    "/hierarchy/android.widget.FrameLayout",
    "//*[contains(@content-desc, 'pad')]",
    "//*[text()='Add']",
    "//*[@hint='What do you need?']",
    "//android.widget.TextView[@index=1]",
    "//*[@text='Add'] | //*[@text='Slow']",
    "//*[matches(@text, 'Item [12]$')]",
]


@pytest.mark.parametrize("path", XPATHS)
def test_xpath(driver, tell, path):
    found = driver.find_elements(AppiumBy.XPATH, path)
    tell(found=[(element.get_attribute("class"), element.text) for element in found])


SELECTORS = [
    'new UiSelector().className("android.widget.Button")',
    'new UiSelector().className("android.widget.Button").instance(1)',
    'new UiSelector().textContains("item 1")',
    'new UiSelector().textStartsWith("ITEM 2")',
    'new UiSelector().textMatches("Item [12]")',
    'new UiSelector().resourceId("org.everytest.shop:id/row").instance(2)',
    'new UiSelector().resourceIdMatches(".*:id/(add|slow)")',
    'new UiSelector().description("pad")',
    'new UiSelector().descriptionContains("PAGE")',
    'new UiSelector().className("android.widget.ListView").childSelector(new UiSelector().text("Item 2"))',
    'new UiSelector().className("android.widget.ListView").childSelector(new UiSelector().className("android.widget.TextView"))',
    'new UiSelector().text("Add").fromParent(new UiSelector().text("Slow"))',
    'new UiSelector().clickable(true).enabled(false)',
    'new UiSelector().checkable(true).checked(false)',
    'new UiSelector().scrollable(true)',
    'new UiSelector().className("android.widget.Button").index(1)',
]


@pytest.mark.parametrize("selector", SELECTORS)
def test_ui_selector(driver, tell, selector):
    found = driver.find_elements(AppiumBy.ANDROID_UIAUTOMATOR, selector)
    tell(found=[(element.get_attribute("class"), element.text) for element in found])
    one = driver.find_element(AppiumBy.ANDROID_UIAUTOMATOR, selector)
    tell(first=one.text)


PREDICATE, CHAIN = "-android predicate string", "-android class chain"
NEWER = [
    (PREDICATE, "text == 'Add'"),
    (PREDICATE, "'Add' = name"),
    (PREDICATE, "text CONTAINS 'Item' AND text <> 'Item 2'"),
    (PREDICATE, "text CONTAINS 'item'"),
    (PREDICATE, "text CONTAINS[c] 'item' && NOT text ENDSWITH '1'"),
    (PREDICATE, "text BEGINSWITH[cd] 'ÍTEM'"),
    (PREDICATE, "text LIKE 'Item ?'"),
    (PREDICATE, "text LIKE[c] '*DD'"),
    (PREDICATE, "text MATCHES 'Item [12]'"),
    (PREDICATE, "text MATCHES 'tem'"),
    (PREDICATE, r"text MATCHES 'Item \d'"),
    (PREDICATE, r"text MATCHES 'Item \\d'"),
    (PREDICATE, r"text == '\u0041dd'"),
    (PREDICATE, "text IN {'Add', 'Slow'}"),
    (PREDICATE, "enabled == false"),
    (PREDICATE, "enabled == NO AND clickable == 1"),
    (PREDICATE, "enabled != true"),
    (PREDICATE, "scrollable == true OR checkable == true"),
    (PREDICATE, "content-desc == NULL AND class == 'android.widget.Button'"),
    (PREDICATE, "content-desc != nil"),
    (PREDICATE, "contentDescription == ''"),
    (PREDICATE, "hint != NULL"),
    (PREDICATE, "resourceId ENDSWITH ':id/row' AND index == 1"),
    (PREDICATE, "bounds.width > 300 AND bounds.height BETWEEN {1, 200}"),
    (PREDICATE, "(text == 'Add' OR text == 'Slow') AND !(text == 'Slow')"),
    (PREDICATE, "text == 'Add' OR text == 'Slow' AND text == 'Item 1'"),
    (PREDICATE, "TRUEPREDICATE"),
    (PREDICATE, "text == 'nothing like it'"),
    (CHAIN, "**/android.widget.Button"),
    (CHAIN, "android.widget.Button"),
    (CHAIN, "**/android.widget.Button[2]"),
    (CHAIN, "**/android.widget.Button[-1]"),
    (CHAIN, "**/android.widget.Button[99]"),
    (CHAIN, "**/android.widget.ListView/*"),
    (CHAIN, "**/android.widget.ListView/**/android.widget.TextView[2]"),
    (CHAIN, "**/android.widget.Button[`text == 'Add'`]"),
    (CHAIN, "**/*[`text CONTAINS 'Item'`][`text ENDSWITH '2'`]"),
    (CHAIN, "**/*[$text == 'Item 2'$]"),
    (CHAIN, "**/*[$text == 'Item 2'$][-1]"),
    (CHAIN, "**/android.widget.Button[`text == 'Add'`]/.."),
    (CHAIN, "**/android.widget.Button[`text == 'Add'`]/^*"),
    (CHAIN, "**/android.widget.Button[`text == 'Add'`]/^*[1]"),
    (CHAIN, "**/android.widget.Button[`text == 'Add'`]/>*"),
    (CHAIN, "**/android.widget.Button[`text == 'Slow'`]/<*"),
    (CHAIN, "**/android.widget.Button[`text == 'Slow'`]/~android.widget.Button"),
    (CHAIN, "**/android.widget.TextView/~android.widget.TextView"),
]


@pytest.mark.parametrize("using, value", NEWER)
def test_predicates_and_chains(driver, tell, using, value):
    found = driver.find_elements(using, value)
    tell(found=[(element.get_attribute("class"), element.get_attribute("resource-id"), element.text) for element in found])


@pytest.mark.parametrize("using, value", [(PREDICATE, "text == 'Add"), (PREDICATE, "txet == 'Add'"), (PREDICATE, "bounds == 'a'"), (PREDICATE, "text IN 'Add'"), (PREDICATE, "text == 'Add' text"), (PREDICATE, "contains == 'a'"), (PREDICATE, "text MATCHES '('"), (CHAIN, "**/android.widget.Button[0]"), (CHAIN, "**/android.widget.Button[a]"), (CHAIN, "**/..[1]"), (CHAIN, "**/android.widget.Button[``]"), (CHAIN, "**/android.widget.Button/")])
def test_says_that_a_predicate_or_a_chain_is_wrong(driver, tell, using, value):
    with pytest.raises(WebDriverException) as raised:
        driver.find_element(using, value)
    tell(error=type(raised.value).__name__)


@pytest.mark.parametrize("using, value", [(PREDICATE, "text CONTAINS 'Item'"), (PREDICATE, "class == 'android.widget.ListView'"), (PREDICATE, "text == 'Add'"), (CHAIN, "*"), (CHAIN, "**/android.widget.TextView[2]"), (CHAIN, ".."), (CHAIN, "~android.widget.Button"), (CHAIN, "^*[1]")])
def test_predicates_and_chains_in_an_element(driver, tell, using, value):
    tell(found=[(element.get_attribute("class"), element.text) for element in by_id(driver, "list").find_elements(using, value)])


WAYS = {
    "accessibility id": "Row {}",
    "class chain": "**/*[`content-desc == 'Row {}'`]",
    "predicate string": "content-desc == 'Row {}'",
    "xpath": "//*[@content-desc='Row {}']",
}


@pytest.mark.parametrize("way", WAYS)
@pytest.mark.parametrize("more", [{}, {"fromStart": True}, {"direction": "up"}, {"direction": "UP", "fromStart": True}, {"maxSwipes": 1}, {"direction": "sideways"}], ids=str)
def test_scrolls_a_way(driver, tell, way, more):
    using = way if way in ("accessibility id", "xpath") else f"-android {way}"
    for name, row in ("down", 30), ("back", 5):
        try:
            driver.execute_script("mobile: scroll", {"strategy": using, "selector": WAYS[way].format(row), **(more if name == "back" else {})})
            tell(**{name: len(driver.find_elements(AppiumBy.ACCESSIBILITY_ID, f"Row {row}"))})
        except WebDriverException as error:
            tell(**{name: type(error).__name__})


def test_finds_in_an_element(driver, tell):
    list = by_id(driver, "list")
    ways = [
        (AppiumBy.CLASS_NAME, TEXT),
        (AppiumBy.XPATH, "//android.widget.TextView"),
        (AppiumBy.XPATH, ".//android.widget.TextView[1]"),
        (AppiumBy.XPATH, "//android.widget.Button"),
        (AppiumBy.ANDROID_UIAUTOMATOR, 'new UiSelector().textContains("Item")'),
        (AppiumBy.CLASS_NAME, "android.widget.ListView"),
        (AppiumBy.ID, f"{SHOP}:id/list"),
        (AppiumBy.XPATH, "//android.widget.ListView"),
    ]
    tell(found=[[element.text for element in list.find_elements(*way)] for way in ways])


@pytest.mark.parametrize("way", [(AppiumBy.XPATH, "//*[@text='a'"), (AppiumBy.XPATH, "//*[contains(text(), 'Add')]"), (AppiumBy.XPATH, "//*[normalize-space(text())='Add']"), (AppiumBy.XPATH, "//*[string-length(text())=3]"), (AppiumBy.XPATH, "//*[lower-case(text())='add']"), (AppiumBy.ANDROID_UIAUTOMATOR, "new UiSelector().nothing()"), ("no strategy", "a"), (AppiumBy.NAME, "Add")])
def test_says_that_a_locator_is_wrong(driver, tell, way):
    with pytest.raises(WebDriverException) as raised:
        driver.find_element(*way)
    tell(error=type(raised.value).__name__)


def test_waits_implicitly(driver):
    driver.implicitly_wait(5)
    try:
        by_id(driver, "slow").click()
        driver.find_element(AppiumBy.XPATH, "//*[@text='Loaded']")
        began = time.monotonic()
        assert driver.find_elements(AppiumBy.ID, f"{SHOP}:id/nothing") == []
        assert time.monotonic() - began >= 5
    finally:
        driver.implicitly_wait(0)


# --- what elements say ---


ATTRIBUTES = [
    "text", "content-desc", "contentDescription", "resource-id", "resourceId", "class", "className", "package", "name", "checkable", "checked",
    "clickable", "enabled", "focusable", "focused", "long-clickable", "longClickable", "password", "scrollable", "selected", "displayed", "bounds", "hint",
    "a11y-focused", "a11y-important", "content-invalid", "context-clickable", "dismissable", "drawing-order", "error", "heading", "input-type", "is-collection",
    "is-collection-item", "live-region", "max-text-length", "multiline", "pane-title", "screen-reader-focusable", "selection-end", "selection-start",
    "showing-hint", "text-entry-key", "text-has-clickable-span", "tooltip-text",
]


@pytest.mark.parametrize("name", ["title", "item", "add", "organic", "off", "list"])
def test_attributes(driver, tell, name):
    element = by_id(driver, name)
    tell(**{attribute: element.get_attribute(attribute) for attribute in ATTRIBUTES})
    tell(rect=element.rect, shown=element.is_displayed(), usable=element.is_enabled(), chosen=element.is_selected())


def test_an_attribute_that_is_not_there(driver, tell):
    with pytest.raises(WebDriverException) as raised:
        by_id(driver, "title").get_attribute("colour")
    tell(error=type(raised.value).__name__)


def test_page_source(driver, tell):
    source = driver.page_source
    nodes = re.findall(r"<([\w.]+) ([^>]*?)/?>", source)
    nodes = [(name, dict(re.findall(r'([\w-]+)="([^"]*)"', rest))) for name, rest in nodes if name != "xml"]
    for _, attributes in nodes:
        # Another one with every start of the app.
        if "window-id" in attributes:
            attributes["window-id"] = "a number"
    tell(names=sorted({key for _, attributes in nodes for key in attributes}), nodes=[[name, *sorted(attributes.items())] for name, attributes in nodes])


def test_window(driver, tell):
    tell(size=driver.get_window_size(), rect=driver.get_window_rect(), orientation=driver.orientation)
    tell(package=driver.current_package, activity=driver.current_activity, context=driver.current_context)


def test_screenshots(driver, tell):
    sizes = [base64.b64decode(picture)[16:24].hex() for picture in [driver.get_screenshot_as_base64(), by_id(driver, "add").screenshot_as_base64]]
    tell(sizes=sizes)


# --- touching ---


def test_types_and_adds(driver, tell):
    field = by_id(driver, "item")
    field.send_keys("Milk")
    tell(typed=field.text)
    field.send_keys(" and eggs")
    tell(more=field.text)
    by_id(driver, "add").click()
    tell(status=status(driver), after=field.text)


def test_clears(driver, tell):
    field = by_id(driver, "item")
    field.send_keys("Milk")
    field.clear()
    tell(cleared=field.text)
    field.send_keys("Tee mit Käse 🧀")
    tell(other=field.text)


@pytest.mark.parametrize("text", ["Milk\n", "Milk\\n"], ids=["a line break", "spelled out"])
def test_enter_ends_a_text(driver, tell, text):
    by_id(driver, "item").send_keys(text)
    tell(status=status(driver), field=by_id(driver, "item").text)


def test_keys(driver, tell):
    by_id(driver, "item").click()
    ActionChains(driver).send_keys("Rye").perform()
    tell(typed=by_id(driver, "item").text)
    driver.press_keycode(67)
    tell(erased=by_id(driver, "item").text)
    driver.press_keycode(66)
    tell(status=status(driver))


def test_keyboard(driver, tell):
    by_id(driver, "item").click()
    WebDriverWait(driver, 10).until(lambda driver: driver.is_keyboard_shown())
    driver.hide_keyboard()
    tell(shown=driver.is_keyboard_shown(), title=by_id(driver, "title").text)


def test_typing_where_nothing_can_be(driver, tell):
    with pytest.raises(WebDriverException) as raised:
        by_id(driver, "title").send_keys("Milk")
    tell(error=type(raised.value).__name__)


def test_checks_a_box(driver, tell):
    box = by_id(driver, "organic")
    box.click()
    tell(checked=box.get_attribute("checked"), selected=box.is_selected())


def test_a_disabled_button(driver, tell):
    by_id(driver, "off").click()
    tell(status=status(driver))


def test_reads_what_comes_a_little_later(driver, tell):
    by_id(driver, "slow").click()
    tell(status=status(driver))


def test_the_same_button_on_every_page(driver, tell):
    by_id(driver, "next").click()
    for number in range(1, 5):
        comes(driver, "title", f"Page {number}")
        by_id(driver, "next").click()
    comes(driver, "title", "Page 5")
    tell(title=by_id(driver, "title").text)
    driver.back()
    comes(driver, "title", "Page 4")
    tell(back=by_id(driver, "title").text)


def test_an_element_of_a_page_that_is_gone(driver, tell):
    row = driver.find_elements(AppiumBy.ID, f"{SHOP}:id/row")[0]
    field = by_id(driver, "item")
    by_id(driver, "next").click()
    comes(driver, "title", "Page 1")
    for name, element in {"one of many": row, "alone": field}.items():
        with pytest.raises(WebDriverException) as raised:
            element.text
        tell(**{name: type(raised.value).__name__})


def test_an_element_that_is_on_the_next_page_too(driver, tell):
    title = by_id(driver, "title")
    by_id(driver, "next").click()
    comes(driver, "title", "Page 1")
    with pytest.raises(WebDriverException) as raised:
        title.text
    tell(error=type(raised.value).__name__)


def test_long_press(driver, tell):
    row = driver.find_element(AppiumBy.XPATH, "//*[@text='Item 2']")
    driver.execute_script("mobile: longClickGesture", {"elementId": row.id, "duration": 1000})
    tell(status=status(driver))


POINTERS = {
    "tap": [[(0, 0)]],
    "hold": [[(0, 0), (0, 0, 900)]],
    "move": [[(0, 40), (0, -40, 300)]],
    "two fingers": [[(-60, 0), (-60, 0, 200)], [(60, 0), (60, 0, 200)]],
}


@pytest.mark.parametrize("name", POINTERS)
def test_pointer_actions(driver, tell, name):
    x, y = center(by_id(driver, "pad"))
    finger(driver, *([(x + right, y + down, *takes) for right, down, *takes in moves] for moves in POINTERS[name]))
    tell(status=status(driver))


def test_taps_at_a_place(driver, tell):
    x, y = center(by_id(driver, "pad"))
    driver.execute_script("mobile: clickGesture", {"x": x, "y": y})
    tell(click=status(driver))
    driver.tap([(x, y)], 900)
    tell(tap=status(driver))


def test_swipes(driver, tell):
    first = by_id(driver, "row").text
    driver.execute_script("mobile: swipeGesture", {"elementId": by_id(driver, "list").id, "direction": "up", "percent": 0.7})
    tell(moved=by_id(driver, "row").text != first)


def test_scrolls_to_an_element(driver, tell):
    row = driver.find_element(AppiumBy.ANDROID_UIAUTOMATOR, 'new UiScrollable(new UiSelector().scrollable(true)).scrollIntoView(new UiSelector().text("Item 30"))')
    tell(text=row.text, shown=row.is_displayed())
    row = driver.find_element(AppiumBy.ANDROID_UIAUTOMATOR, 'new UiScrollable(new UiSelector().scrollable(true)).scrollTextIntoView("Item 3")')
    tell(back=row.text)


def test_scrolls_until_the_end(driver, tell):
    area = by_id(driver, "list")
    for count in range(20):
        if not driver.execute_script("mobile: scrollGesture", {"elementId": area.id, "direction": "down", "percent": 1.0}):
            break
    tell(ended=count < 19, last=driver.find_elements(AppiumBy.ID, f"{SHOP}:id/row")[-1].text)


# --- the app and the device ---


def test_a_dialog(driver, tell):
    by_id(driver, "ask").click()
    WebDriverWait(driver, 20).until(expected.presence_of_element_located((AppiumBy.ID, "android:id/alertTitle")))
    tell(title=driver.find_element(AppiumBy.ID, "android:id/alertTitle").text, behind=len(driver.find_elements(AppiumBy.XPATH, "//*[@text='Shopping']")))
    driver.find_element(AppiumBy.ID, "android:id/button1")
    tell(text=driver.switch_to.alert.text)
    driver.find_element(AppiumBy.ID, "android:id/button2").click()
    comes(driver, "title", "Shopping")
    tell(kept=status(driver))
    by_id(driver, "ask").click()
    WebDriverWait(driver, 20).until(expected.alert_is_present())
    driver.switch_to.alert.accept()
    comes(driver, "title", "Shopping")
    tell(emptied=status(driver))


def test_no_dialog(driver, tell):
    with pytest.raises(WebDriverException) as raised:
        driver.switch_to.alert.accept()
    tell(error=type(raised.value).__name__)


def test_stops_and_starts_the_app(driver, tell):
    tell(front=driver.query_app_state(SHOP))
    driver.press_keycode(3)
    time.sleep(1)
    tell(behind=driver.query_app_state(SHOP))
    driver.activate_app(SHOP)
    comes(driver, "title", "Shopping")
    tell(again=driver.query_app_state(SHOP), status=status(driver))
    tell(stopped=driver.terminate_app(SHOP), state=driver.query_app_state(SHOP))
    driver.activate_app(SHOP)
    comes(driver, "title", "Shopping")
    tell(started=status(driver), other=driver.is_app_installed("org.example.nothing"), shop=driver.is_app_installed(SHOP))


def test_goes_to_the_background(driver, tell):
    by_id(driver, "item").send_keys("Milk")
    driver.background_app(1)
    comes(driver, "title", "Shopping")
    tell(kept=by_id(driver, "item").text)


def test_opens_a_link(driver, tell):
    driver.execute_script("mobile: deepLink", {"url": "shop://milk", "package": SHOP})
    tell(status=status(driver))


def test_turns(driver, tell):
    driver.orientation = "LANDSCAPE"
    try:
        tell(landscape=driver.orientation, size=driver.get_window_size())
    finally:
        driver.orientation = "PORTRAIT"
    tell(portrait=driver.orientation)


def test_files(driver, tell):
    path = "/data/local/tmp/everytest-compat.txt"
    driver.push_file(path, base64.b64encode("Käse\n".encode() * 30_000).decode())
    tell(length=len(base64.b64decode(driver.pull_file(path))))


def test_reads_the_clipboard(driver, tell):
    driver.set_clipboard_text("Something else")
    field = by_id(driver, "item")
    field.send_keys("Käse 🧀")
    field.click()
    # The app copies it itself: all of the field, with the keys for it.
    adb("shell", "input keycombination 113 29; input keycombination 113 31")
    WebDriverWait(driver, 20).until(lambda driver: driver.get_clipboard_text() == "Käse 🧀")
    tell(copied=driver.get_clipboard_text())


def test_settings(driver, tell):
    driver.update_settings({"waitForIdleTimeout": 100})
    tell(now=driver.get_settings()["waitForIdleTimeout"])
    driver.update_settings({"waitForIdleTimeout": 10000})


def test_the_setting_of_xpath(driver, tell):
    path = (AppiumBy.XPATH, "//*[matches(@text, 'Item [12]$')]")
    tell(before=len(driver.find_elements(*path)))
    driver.update_settings({"enforceXPath1": True})
    try:
        tell(found=len(driver.find_elements(*path)))
    except WebDriverException as error:
        tell(error=type(error).__name__)
    finally:
        driver.update_settings({"enforceXPath1": False})
    tell(after=len(driver.find_elements(*path)))


def test_the_setting_of_hidden_elements(driver, tell):
    names = lambda: [element.get_attribute("class") for element in driver.find_elements(AppiumBy.XPATH, "//*")]
    driver.update_settings({"allowInvisibleElements": True})
    try:
        tell(all=names())
    finally:
        driver.update_settings({"allowInvisibleElements": False})
    tell(shown=names())


def test_the_setting_of_waiting(driver, tell):
    driver.update_settings({"waitForIdleTimeout": 0})
    try:
        by_id(driver, "slow").click()
        tell(at_once=status(driver))
    finally:
        driver.update_settings({"waitForIdleTimeout": 10000})
    by_id(driver, "slow").click()
    tell(waits=status(driver))


def test_a_command_that_is_not_there(driver, tell):
    with pytest.raises(WebDriverException) as raised:
        driver.execute_script("mobile: makeCoffee", {})
    tell(error=type(raised.value).__name__)


def test_reads_the_network(driver, tell):
    for name, state in {"off": {"wifi": False, "data": False}, "on": {"wifi": True, "data": True}}.items():
        driver.execute_script("mobile: setConnectivity", state)
        tell(**{name: [driver.network_connection, driver.execute_script("mobile: getConnectivity", {}), driver.execute_script("mobile: getConnectivity", {"services": ["wifi"]})]})


def test_reads_about_the_device(driver, tell):
    about = driver.execute_script("mobile: deviceInfo", {})
    for network in about["networks"]:
        # A phone changes these from one moment to the next.
        for name in ["linkDownBandwidthKbps", "linkUpstreamBandwidthKbps", "signalStrength"]:
            network["capabilities"][name] = type(network["capabilities"][name]).__name__
    # Android gives every app that asks another one, and leaves out zeros at its beginning.
    tell(**{**about, "androidId": bool(re.fullmatch("[0-9a-f]{8,16}", about["androidId"]))})


def test_lists_the_apps(driver, tell):
    apps = driver.execute_script("mobile: listApps", {})
    # Each tool has put its own on the phone.
    others = [name for name in apps if not name.startswith(("io.appium.", "org.everytest.companion"))]
    tell(others=sorted(others), shop=apps[SHOP])


def test_reads_the_notifications(driver, tell):
    adb("shell", f"pm grant {SHOP} android.permission.POST_NOTIFICATIONS")
    for time_, news, count in [("first", "Milk", 1), ("again", "Rye", 2), ("gone", "", 2)]:
        adb("shell", f"am start -W -n {SHOP}/.Main --es news '{news}'")
        time.sleep(2)
        told = driver.execute_script("mobile: getNotifications")["statusBarNotifications"]
        # The key and the time are of this installation.
        ours = [{**each, "key": each["key"].count("|"), "groupKey": each["groupKey"].count("|"), "postTime": each["postTime"] > 0} for each in told if each["packageName"] == SHOP]
        # Those before are from earlier rounds.
        assert len(ours) >= count
        tell(**{time_: ours[:count]})


def test_resets_the_cache(driver, tell):
    before = [row.text for row in driver.find_elements(AppiumBy.CLASS_NAME, TEXT)]
    tell(answer=driver.execute_script("mobile: resetAccessibilityCache", {}))
    tell(same=[row.text for row in driver.find_elements(AppiumBy.CLASS_NAME, TEXT)] == before)


def test_reads_the_log(driver, tell):
    tell(has_it="logcat" in driver.log_types)
    lines = driver.get_log("logcat")
    for time_ in ["first", "second"]:
        mark = f"mark {time.time_ns()}"
        adb("shell", f"log -t shop {mark}")
        time.sleep(1)
        known, lines = lines, driver.get_log("logcat")
        told = [entry for entry in lines if mark in entry["message"]]
        if not told:
            ends = [each[-1]["message"][:60] for each in (known, lines) if each]
            raise AssertionError(f"{time_}: not among {len(lines)} lines after {ends}, and the device has {adb('shell', f'logcat -d -v threadtime -s shop | grep {mark[5:]}')}")
        new = driver.get_log("logcat")
        again = [entry for entry in new if mark in entry["message"]]
        lines = new or lines
        tell(**{time_: [len(told), len(again), told[0]["level"], abs(told[0]["timestamp"] / 1000 - time.time()) < 60]})


def seconds_of(film):
    """What the head of an MP4 says about its length."""
    film = base64.b64decode(film)
    head = film.index(b"mvhd") + 4
    assert film[4:8] == b"ftyp" and film[head] == 0
    return int.from_bytes(film[head + 16 : head + 20], "big") / int.from_bytes(film[head + 12 : head + 16], "big")


def test_films_the_screen(driver, tell):
    films = lambda: bool(adb("shell", "pidof screenrecord").strip())
    tell(without_one=driver.stop_recording_screen(), before=films())
    for options in [{}, {"timeLimit": "600", "bitRate": "4000000"}]:
        started = driver.start_recording_screen(**options)
        during = films()
        # A screen that stands still adds nothing to the film.
        for _ in range(4):
            by_id(driver, "add").click()
            time.sleep(1)
        film = driver.stop_recording_screen()
        tell(**{f"with {options}": [started, during, films(), 1 < seconds_of(film) < 30]})
    driver.start_recording_screen()
    by_id(driver, "add").click()
    time.sleep(2)
    tell(started_again=len(driver.start_recording_screen()) > 1000, forced=driver.start_recording_screen(forceRestart=True))
    driver.stop_recording_screen()
    tell(after=films())


# --- these have to fail ---


def test_fails_a_wrong_text(driver):
    by_id(driver, "add").click()
    assert status(driver) == "Added Milk"


def test_fails_a_missing_element(driver):
    by_id(driver, "nothing").click()


def test_fails_waiting_for_what_does_not_come(driver):
    WebDriverWait(driver, 3).until(expected.visibility_of_element_located((AppiumBy.ID, f"{SHOP}:id/nothing")))


def test_fails_a_button_that_is_off(driver):
    WebDriverWait(driver, 3).until(expected.element_to_be_clickable((AppiumBy.ID, f"{SHOP}:id/off"))).click()


def test_fails_what_is_only_further_down(driver):
    driver.find_element(AppiumBy.XPATH, "//*[@text='Item 40']")


def test_fails_an_app_that_is_not_there(driver):
    driver.activate_app("org.example.nothing")


def test_fails_a_dialog_that_covers_the_button(driver):
    by_id(driver, "ask").click()
    driver.find_element(AppiumBy.XPATH, "//*[@text='Add']").click()
