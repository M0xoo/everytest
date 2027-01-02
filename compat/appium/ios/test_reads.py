"""What tests read from an app, written as a team would for Appium. Those named `test_fails_…` have to fail everywhere."""

import base64
import struct
import time
import xml.etree.ElementTree as xml

import pytest
from appium.webdriver.common.appiumby import AppiumBy


def named(driver, name):
    return driver.find_element(AppiumBy.ACCESSIBILITY_ID, name)


def words(elements):
    return [element.get_attribute("name") or element.get_attribute("label") for element in elements]


def test_finds_by_every_strategy(driver, tell):
    ways = {
        "accessibility id": (AppiumBy.ACCESSIBILITY_ID, "add"),
        "id": (AppiumBy.ID, "add"),
        "name": (AppiumBy.NAME, "add"),
        "class": (AppiumBy.CLASS_NAME, "XCUIElementTypeSwitch"),
        "xpath": (AppiumBy.XPATH, "//XCUIElementTypeButton[@name='add']"),
        "predicate": (AppiumBy.IOS_PREDICATE, "type == 'XCUIElementTypeButton' AND name == 'add'"),
        "class chain": (AppiumBy.IOS_CLASS_CHAIN, "**/XCUIElementTypeButton[`name == 'add'`]"),
    }
    tell(**{name: driver.find_element(*way).get_attribute("label") for name, way in ways.items()})


def test_finds_in_an_element(driver, tell):
    table = named(driver, "list")
    for using, value in [
        (AppiumBy.CLASS_NAME, "XCUIElementTypeStaticText"),
        (AppiumBy.XPATH, ".//XCUIElementTypeStaticText[@label='Item 2']"),
        (AppiumBy.IOS_PREDICATE, "label BEGINSWITH 'Item 1'"),
        (AppiumBy.IOS_CLASS_CHAIN, "XCUIElementTypeCell[1]/XCUIElementTypeStaticText"),
        (AppiumBy.ACCESSIBILITY_ID, "add"),
        (AppiumBy.ACCESSIBILITY_ID, "list"),
        (AppiumBy.CLASS_NAME, "XCUIElementTypeTable"),
        (AppiumBy.IOS_PREDICATE, "name == 'list'"),
        (AppiumBy.IOS_CLASS_CHAIN, "**/XCUIElementTypeTable"),
    ]:
        tell(**{f"{using} {value}": words(table.find_elements(using, value))})


XPATHS = [
    "//XCUIElementTypeButton",
    "//XCUIElementTypeButton[@enabled='false']",
    "//*[contains(@label, 'Item 1')]",
    "//*[@name='add']/following-sibling::XCUIElementTypeButton[1]",
    "//*[@name='add']/..",
    "(//XCUIElementTypeCell)[last()]",
    "//XCUIElementTypeTable/XCUIElementTypeCell[2]//XCUIElementTypeStaticText",
    "/XCUIElementTypeApplication",
    "//*[@visible='true' and starts-with(@name, 'u')]",
]


@pytest.mark.parametrize("path", XPATHS)
def test_xpath(driver, tell, path):
    tell(found=words(driver.find_elements(AppiumBy.XPATH, path)))


PREDICATES = [
    "label == 'Add'",
    "label CONTAINS[c] 'ITEM 1'",
    "type IN {'XCUIElementTypeTextField', 'XCUIElementTypeSecureTextField'}",
    "enabled == false",
    "name LIKE 'Item ?'",
    "value == '0' AND visible == 1",
    "NOT (name BEGINSWITH 'Item') AND type == 'XCUIElementTypeStaticText'",
    "name MATCHES '(add|off)'",
]


@pytest.mark.parametrize("predicate", PREDICATES)
def test_predicate(driver, tell, predicate):
    tell(found=words(driver.find_elements(AppiumBy.IOS_PREDICATE, predicate)))


CHAINS = [
    "**/XCUIElementTypeCell",
    "**/XCUIElementTypeCell[3]",
    "**/XCUIElementTypeCell[-1]",
    "**/XCUIElementTypeTable/XCUIElementTypeCell[`label == 'Item 2'`]",
    "**/XCUIElementTypeCell[$label == 'Item 4'$]",
    "**/*[`name == 'urgent'`]",
    "XCUIElementTypeWindow[1]/**/XCUIElementTypeButton[2]",
]


@pytest.mark.parametrize("chain", CHAINS)
def test_class_chain(driver, tell, chain):
    tell(found=words(driver.find_elements(AppiumBy.IOS_CLASS_CHAIN, chain)))


@pytest.mark.parametrize("name", ["count", "item", "secret", "urgent", "add", "off", "Without an identifier", "list", "Item 2", "Item 40"])
def test_attributes(driver, tell, name):
    element = named(driver, name)
    tell(**{key: element.get_attribute(key) for key in ("type", "name", "label", "value", "enabled", "visible", "selected", "index")})
    tell(text=element.text, tag=element.tag_name, rect=element.rect, location=element.location, size=element.size)
    tell(displayed=element.is_displayed(), enabled_=element.is_enabled(), selected_=element.is_selected())


def test_attributes_of_a_field_with_text(driver, tell):
    field = named(driver, "item")
    field.send_keys("Milk")
    tell(text=field.text, value=field.get_attribute("value"), label=field.get_attribute("label"))


def test_source(driver, tell):
    source = xml.fromstring(driver.page_source.encode())
    # The app is started anew for each test.
    assert int(source[0].attrib.pop("processId")) > 0
    tell(source=xml.canonicalize(xml.tostring(source, encoding="unicode"), strip_text=True))


def test_window(driver, tell):
    tell(size=driver.get_window_size(), rect=driver.get_window_rect())


def test_screenshots(driver, tell):
    picture = base64.b64decode(driver.get_screenshot_as_base64())
    tell(png=picture[:8].hex(), size=struct.unpack(">II", picture[16:24]))


def test_implicit_wait(driver, tell):
    driver.implicitly_wait(2)
    began = time.monotonic()
    found = driver.find_elements(AppiumBy.ACCESSIBILITY_ID, "nobody")
    took = time.monotonic() - began
    driver.implicitly_wait(0)
    assert took >= 2
    tell(found=len(found))


def test_session(session, tell):
    told = session.capabilities
    tell(**{name: told.get(name, told.get(f"appium:{name}")) for name in ("platformName", "automationName", "udid")})


def test_fails_a_missing_element(driver):
    named(driver, "nobody")


def test_fails_a_wrong_text(driver):
    assert named(driver, "count").text == "3 added"


def test_fails_a_broken_predicate(driver):
    driver.find_element(AppiumBy.IOS_PREDICATE, "label ==")


def test_fails_a_strategy_of_android(driver):
    driver.find_element(AppiumBy.ANDROID_UIAUTOMATOR, "new UiSelector()")


def test_fails_an_unknown_command(driver):
    driver.execute_script("mobile: thereIsNoSuchThing", {})
