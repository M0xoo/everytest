"""Web views: every command that changes a page, twice, with what the page itself says in the log of the app, and what is read there."""

import itertools

import pytest
from appium.webdriver.common.appiumby import AppiumBy
from selenium.common.exceptions import WebDriverException
from selenium.webdriver.common.keys import Keys
from selenium.webdriver.support import expected_conditions as expected
from selenium.webdriver.support.ui import WebDriverWait

from conftest import SHOP, adb, doing

VIEW = f"WEBVIEW_{SHOP}"


def css(driver, path):
    return driver.find_element(AppiumBy.CSS_SELECTOR, path)


@pytest.fixture
def page(session):
    """The app with its web page, in the context of the page."""
    session.switch_to.context("NATIVE_APP")
    adb("shell", f"am start -W --activity-clear-task -n {SHOP}/.Web")
    WebDriverWait(session, 60).until(lambda driver: VIEW in driver.contexts)
    session.switch_to.context(VIEW)
    WebDriverWait(session, 30, ignored_exceptions=[WebDriverException]).until(lambda driver: css(driver, "#far"))
    yield session
    session.switch_to.context("NATIVE_APP")


def in_native(driver):
    driver.switch_to.context("NATIVE_APP")
    driver.press_keycode(4)


SIZES = itertools.cycle(["l", "s"])
COMMANDS = {
    "click": lambda page: css(page, "#add").click(),
    "click a box": lambda page: css(page, "#organic").click(),
    "click what is far below": lambda page: css(page, "#far").click(),
    "send keys": lambda page: css(page, "#item").send_keys("Milk 2"),
    "send keys and enter": lambda page: css(page, "#item").send_keys("Milk", Keys.ENTER),
    "send keys to delete": lambda page: css(page, "#item").send_keys(Keys.BACKSPACE),
    "clear": lambda page: (page.execute_script("document.querySelector('#item').value = 'Rye'"), css(page, "#item").clear()),
    "clear what was typed": lambda page: (css(page, "#item").send_keys("ab"), css(page, "#item").clear()),
    "choose": lambda page: css(page, f"#size option[value={next(SIZES)}]").click(),
    "choose what is chosen": lambda page: css(page, "#size option[value=s]").click(),
    "script": lambda page: page.execute_script("arguments[0].click(); return 1", css(page, "#add")),
    "open an address": lambda page: page.get("https://shop.test/second"),
    "refresh": lambda page: page.refresh(),
}


@pytest.mark.parametrize("command", COMMANDS)
def test_web_effect(outside, page, tell, command):
    for time_ in ["first", "second"]:
        before = outside.settled()
        outside.begin()
        with doing():
            COMMANDS[command](page)
        tell(**{time_: outside.settled(), f"before the {time_}": {**before, "log": []}})


@pytest.mark.parametrize("command", ["follow a link", "back"])
def test_web_effect_of_going(outside, page, tell, command):
    for time_ in ["first", "second"]:
        page.execute_script("location.href = 'https://shop.test/'")
        WebDriverWait(page, 30, ignored_exceptions=[WebDriverException]).until(lambda driver: css(driver, "#far"))
        if command == "back":
            css(page, "#next").click()
            WebDriverWait(page, 30).until(expected.title_is("Second page"))
        before = outside.settled()
        outside.begin()
        with doing():
            css(page, "#next").click() if command == "follow a link" else page.back()
        tell(**{time_: outside.settled(), f"before the {time_}": {**before, "log": []}})


def test_web_effect_of_switching(outside, page, tell):
    """After the switch the back key is that of the phone, and not of the page."""
    for time_ in ["first", "second"]:
        adb("shell", f"am start -W -n {SHOP}/.Main; am start -W -n {SHOP}/.Web")
        WebDriverWait(page, 60).until(lambda driver: VIEW in driver.contexts)
        page.switch_to.context(VIEW)
        before = outside.settled()
        outside.begin()
        with doing():
            in_native(page)
        tell(**{time_: outside.settled(), f"before the {time_}": {**before, "log": []}})


def test_web_contexts(page, tell):
    tell(all=page.contexts, now=page.context)
    page.switch_to.context("NATIVE_APP")
    tell(then=page.context)
    with pytest.raises(WebDriverException) as raised:
        page.switch_to.context("WEBVIEW_org.example.nothing")
    tell(missing=type(raised.value).__name__)


def test_web_finds(page, tell):
    ways = {
        "css": (AppiumBy.CSS_SELECTOR, ".row"),
        "xpath": (AppiumBy.XPATH, "//li[contains(text(), 'i')]"),
        "id": (AppiumBy.ID, "head"),
        "name": (AppiumBy.NAME, "item"),
        "class": (AppiumBy.CLASS_NAME, "main"),
        "tag": (AppiumBy.TAG_NAME, "button"),
        "link": (AppiumBy.LINK_TEXT, "To the second page"),
        "part of a link": (AppiumBy.PARTIAL_LINK_TEXT, "second"),
        "nothing": (AppiumBy.CSS_SELECTOR, "#nothing"),
    }
    for name, way in ways.items():
        try:
            tell(**{name: [element.text for element in page.find_elements(*way)]})
        except WebDriverException as error:
            tell(**{name: type(error).__name__})
    tell(within=[element.text for element in css(page, "ul").find_elements(AppiumBy.TAG_NAME, "li")])


def test_web_reads(page, tell):
    names = ["value", "class", "placeholder", "disabled", "checked", "href", "nothing", "type", "id"]
    for of in ["#head", "#item", "#add", "#organic", "#off", "#hidden", "#next", "#size"]:
        element = css(page, of)
        tell(**{of: {
            "text": element.text, "tag": element.tag_name, "shown": element.is_displayed(), "on": element.is_enabled(),
            "chosen": element.is_selected(), "rect": element.rect, "color": element.value_of_css_property("color"),
            **{name: element.get_attribute(name) for name in names},
        }})
    tell(title=page.title, address=page.current_url, source="Fresh <b>bread</b>" in page.page_source)


def test_web_scripts(page, tell):
    scripts = {
        "sum": ("return arguments[0] + arguments[1]", 1, 2),
        "nothing": ("document.title",),
        "a list": ("return [1, 'a', null, true, { b: [2.5] }]",),
        "a promise": ("return Promise.resolve('later')",),
    }
    tell(**{name: page.execute_script(*script) for name, script in scripts.items()})
    tell(element=page.execute_script("return document.querySelector('#add')").text)
    tell(late=page.execute_async_script("const done = arguments[0]; setTimeout(() => done('done'), 100)"))
    with pytest.raises(WebDriverException) as raised:
        page.execute_script("return nothing.at.all")
    tell(error=type(raised.value).__name__)


def error_of(do):
    with pytest.raises(WebDriverException) as raised:
        do()
    return type(raised.value).__name__


def test_web_refuses(page, tell):
    head = css(page, "#head")
    tell(
        missing=error_of(lambda: css(page, "#nothing")),
        wrong_css=error_of(lambda: css(page, "#[")),
        wrong_xpath=error_of(lambda: page.find_element(AppiumBy.XPATH, "//*[")),
        hidden=error_of(lambda: css(page, "#hidden").click()),
        write_into_a_title=error_of(lambda: head.send_keys("a")),
        clear_a_title=error_of(lambda: head.clear()),
    )
    page.get("https://shop.test/second")
    tell(stale=error_of(lambda: head.text))


def test_fails_web_a_wrong_title(page):
    assert page.title == "Second page"


def test_fails_web_a_button_that_is_not_there(page):
    css(page, "#pay").click()
