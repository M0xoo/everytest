#!/usr/bin/python3
"""Somebody else at this computer, who does not know of EveryTest: writes in a window of their own, and notes what changes around it."""
import glob
import json
import os
import sys
import threading
import time

import gi

gi.require_version("GdkX11", "3.0")
gi.require_version("Gtk", "3.0")
from gi.repository import GdkX11, GLib, Gtk  # noqa: E402, F401
from Xlib import X, XK, display, protocol  # noqa: E402
from Xlib.ext import xtest  # noqa: E402

screen = display.Display()
root = screen.screen().root
FRONT = screen.intern_atom("_NET_ACTIVE_WINDOW")
PID = screen.intern_atom("_NET_WM_PID")


def running():
    count = 0
    for name in glob.glob("/proc/[0-9]*/"):
        try:
            with open(name + "cmdline", "rb") as given, open(name + "stat") as told:
                is_app = any(part.endswith(b"/recorder.py") for part in given.read().split(b"\0"))
                count += is_app and told.read().rpartition(") ")[2][0] not in "ZX"
        except OSError:
            pass
    return count


def front():
    window = root.get_full_property(FRONT, X.AnyPropertyType)
    try:
        return screen.create_resource_object("window", window.value[0]).get_full_property(PID, X.AnyPropertyType).value[0]
    except Exception:  # there is none, or it closed just now
        return 0


class Bystander(Gtk.Window):
    def __init__(self, is_watching):
        super().__init__(title="Bystander", default_width=300, default_height=200)
        self.text = Gtk.TextView()
        self.add(self.text)
        self.before = None
        self.show_all()
        self.take_front()
        if is_watching:
            GLib.timeout_add(20, self.look)
            threading.Thread(target=self.listen, daemon=True).start()
        else:
            GLib.timeout_add(1000, Gtk.main_quit)

    def listen(self):
        for _ in sys.stdin:
            GLib.idle_add(self.take_front)
        GLib.idle_add(Gtk.main_quit)

    def take_front(self):
        """Asks as a task bar does, which nobody refuses."""
        window = screen.create_resource_object("window", self.get_window().get_xid())
        asked = protocol.event.ClientMessage(window=window, client_type=FRONT, data=(32, [2, X.CurrentTime, 0, 0, 0]))
        root.send_event(asked, X.SubstructureRedirectMask | X.SubstructureNotifyMask)
        screen.flush()
        self.text.grab_focus()

    def look(self):
        mouse = root.query_pointer()
        text = self.text.get_buffer()
        now = {
            "front": front(),
            "mouse": [mouse.root_x, mouse.root_y],
            "running": running(),
            "text": text.get_text(*text.get_bounds(), False),
        }
        if now != self.before:
            print(json.dumps({"at": int(time.time() * 1000), **now}), flush=True)
        self.before = now
        return True


def press():
    is_over = threading.Event()
    threading.Thread(target=lambda: (sys.stdin.read(), is_over.set()), daemon=True).start()
    sent = ""
    while not is_over.is_set():
        letter = "asdfhgzx"[len(sent) % 8]
        key = screen.keysym_to_keycode(XK.string_to_keysym(letter))
        xtest.fake_input(screen, X.KeyPress, key)
        xtest.fake_input(screen, X.KeyRelease, key)
        screen.sync()
        sent += letter
        time.sleep(0.05)
    print(sent)


if sys.argv[1] == "move":
    xtest.fake_input(screen, X.MotionNotify, detail=True, x=40, y=40)
    screen.sync()
elif sys.argv[1] == "keys":
    press()
else:
    Bystander(sys.argv[1] == "watch")
    Gtk.main()
