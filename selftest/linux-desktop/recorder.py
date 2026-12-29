#!/usr/bin/python3
"""The workbench, which writes what happens to it into a file of its own in $RECORDS. With $IGNORES nothing has an effect."""
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "../../examples/desktop/linux"))
sys.dont_write_bytecode = True

from workbench import Gtk, Workbench  # noqa: E402


class Recorder(Workbench):
    def __init__(self):
        self.record = open(os.path.join(os.environ["RECORDS"], f"{os.getpid()}.txt"), "w", buffering=1)
        super().__init__()
        self.is_down = False
        self.shelf.get_vadjustment().connect("value-changed", self.scrolled)
        text = self.letter.get_buffer()
        text.connect("changed", lambda _: self.note("Letter " + text.get_text(*text.get_bounds(), False)))
        self.letter.set_editable("IGNORES" not in os.environ)

    def scrolled(self, place):
        # what is looked for can be seen a little before the very top
        if self.is_down != (place.get_value() > place.get_page_size() / 2):
            self.is_down = not self.is_down
            self.note("Scrolled down" if self.is_down else "Scrolled up")

    def note(self, what):
        print(what, file=self.record)

    def say(self, text):
        if "IGNORES" not in os.environ:
            super().say(text)
            self.note(text)


Recorder()
Gtk.main()
