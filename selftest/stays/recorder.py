#!/usr/bin/python3
"""Notes, which writes what happens to it into a file of its own in $EFFECTS, as the apps of Mac and Windows do."""
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "../../examples/desktop/linux"))
sys.dont_write_bytecode = True

import notes  # noqa: E402

folder = os.environ.get("EFFECTS")
record = open(os.path.join(folder, f"{os.getpid()}.txt") if folder else os.devnull, "w", buffering=1)


class Recorder(notes.Notes):
    def __init__(self, app):
        super().__init__(app)
        self.title.connect("changed", lambda title: print(f"text of title={title.get_text()}", file=record))
        self.pinned.connect("toggled", lambda pinned: print(f"Pinned is {pinned.get_active()}", file=record))
        self.add.connect("clicked", lambda _: print("clicked add", file=record))


notes.Notes = Recorder
notes.App().run()
