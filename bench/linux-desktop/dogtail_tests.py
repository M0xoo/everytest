"""The tests of everytest/workbench.spec.ts with dogtail. FAST=1 takes its pauses out, and waits for what is expected instead."""
import os
import subprocess
import time
import unittest

from dogtail.config import config

if os.environ.get("FAST"):
    config.action_delay = config.default_delay = config.typing_delay = 0
    config.search_back_off_delay = 0.01

from dogtail import rawinput, tree  # noqa: E402

APP = os.path.join(os.path.dirname(os.path.abspath(__file__)), "../../selftest/linux-desktop/recorder.py")


def until(holds):
    end = time.monotonic() + 5
    while True:
        try:
            if holds():
                return
        except Exception:  # it may not be there yet
            pass
        if time.monotonic() > end:
            raise AssertionError("it did not come to this")
        time.sleep(0.01)


class Workbench(unittest.TestCase):
    def setUp(self):
        self.process = subprocess.Popen([APP])
        self.addCleanup(self.stop)
        until(lambda: self.find("Ready", "label"))

    def stop(self):
        self.process.kill()
        self.process.wait()
        until(lambda: not tree.root.is_child("recorder.py", "application", retry=False))

    def find(self, name, role):
        app = tree.root.child("recorder.py", "application", retry=False)
        return app.find_child(lambda node: node.name == name and node.role_name == role and node.showing, retry=False)

    def click(self, name, role):
        until(lambda: self.find(name, role).size[0] > 0)
        self.find(name, role).click()

    def test_uses_a_menu(self):
        self.click("Bench", "menu")
        self.click("Empty", "menu item")
        until(lambda: self.find("Emptied", "label"))

    def test_chooses_from_a_table(self):
        self.click("Tools", "page tab")
        self.click("Tool 2", "table cell")
        until(lambda: self.find("Chose Tool 2", "label"))
        self.click("Tool 4", "table cell")
        until(lambda: self.find("Chose Tool 4", "label"))

    def test_uses_inputs(self):
        self.click("Inputs", "page tab")
        self.click("Pine", "radio button")
        until(lambda: self.find("Made of pine", "label"))
        self.click("Light", "toggle button")
        until(lambda: self.find("Light on", "label"))
        self.click("Light", "toggle button")
        until(lambda: self.find("Light off", "label"))

    def test_writes_a_letter(self):
        self.click("Inputs", "page tab")
        self.click("Letter", "text")
        rawinput.type_text("Dear Ada, thanks for the chair")
        until(lambda: self.find("Letter", "text").text == "Dear Ada, thanks for the chair")


if __name__ == "__main__":
    unittest.main()
