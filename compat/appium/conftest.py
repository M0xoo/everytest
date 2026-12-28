import json
import os
from pathlib import Path

import pytest
from appium import webdriver
from appium.options.android import UiAutomator2Options
from appium.webdriver.common.appiumby import AppiumBy

APP = str(Path(__file__).resolve().parent / "app" / "shop.apk")


def connect(**capabilities):
    options = UiAutomator2Options().load_capabilities({"platformName": "Android", "appium:automationName": "UiAutomator2", "appium:udid": os.environ["DEVICE"], **capabilities})
    return webdriver.Remote(os.environ["SERVER"], options=options)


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
    session.find_element(AppiumBy.ID, "org.everytest.shop:id/list")
    return session


@pytest.fixture
def tell(request):
    """Notes what the server said, to compare it with what the other one says."""
    said = {}
    yield lambda **answers: said.update(answers)
    with open(os.environ["SAID"], "a") as file:
        file.write(json.dumps([request.node.name, said], default=str) + "\n")
