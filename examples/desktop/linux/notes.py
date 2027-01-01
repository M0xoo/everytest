#!/usr/bin/python3
"""What Notes.swift is on a Mac and Notes.cs on Windows, as far as tests can tell. Written with GTK 4."""
import os

import gi

gi.require_version("Gdk", "4.0")
gi.require_version("Gtk", "4.0")
from gi.repository import Gdk, Gio, Gtk  # noqa: E402

COLORS = ["Yellow", "Blue", "Green"]


def named(widget, name):
    widget.update_property([Gtk.AccessibleProperty.LABEL], [name])
    return widget


class Notes(Gtk.ApplicationWindow):
    def __init__(self, app):
        super().__init__(application=app, title="Notes", default_width=420, default_height=560, show_menubar=True)
        self.count = 0
        self.chosen = None
        self.title = named(Gtk.Entry(placeholder_text="Title"), "Title")
        self.pinned = Gtk.CheckButton(label="Pinned")
        self.color = named(Gtk.DropDown.new_from_strings(COLORS), "Color")
        self.size = named(Gtk.Scale.new_with_range(Gtk.Orientation.HORIZONTAL, 8, 24, 1), "Size")
        self.size.set_value(12)
        self.add = Gtk.Button(label="Add", sensitive=False)
        self.summary = Gtk.Label()
        self.status = Gtk.Label(label="Ready")
        self.notes = named(Gtk.ListBox(activate_on_single_click=False), "Notes")
        for idea in range(1, 80):
            self.notes.append(Gtk.Label(label=f"Idea {idea}"))

        self.title.connect("changed", lambda _: self.add.set_sensitive(self.title.get_text() != ""))
        self.color.connect("notify::selected", lambda *_: self.summarize())
        self.size.connect("value-changed", lambda _: self.summarize())
        self.add.connect("clicked", lambda _: self.add_note())
        self.notes.connect("row-selected", lambda _, row: self.choose(row))
        self.notes.connect("row-activated", lambda _, row: self.say(f"Opened {row.get_child().get_label()}"))
        self.offer_menu()

        crash = Gtk.Button(label="Crash")
        crash.connect("clicked", lambda _: os.abort())
        second = Gtk.Button(label="New window")
        second.connect("clicked", lambda _: Second(self).present())
        buttons = Gtk.Box(spacing=6)
        for button in (self.add, crash, second):
            buttons.append(button)
        around = Gtk.ScrolledWindow(vexpand=True, child=self.notes)
        inside = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=6, margin_start=12, margin_end=12, margin_bottom=12)
        for part in (self.title, self.pinned, self.color, self.size, buttons, self.summary, self.status, around):
            inside.append(part)
        self.set_child(inside)
        self.summarize()

        for name, act in (("select", lambda *_: self.title.select_region(0, -1)), ("delete", lambda *_: self.delete_all())):
            action = Gio.SimpleAction(name=name)
            action.connect("activate", act)
            self.add_action(action)
        self.add_action(Gio.SimpleAction(name="undo", enabled=False))

    def offer_menu(self):
        menu = Gio.Menu()
        menu.append("Copy note", "win.copy")
        copy = Gio.SimpleAction(name="copy")
        copy.connect("activate", lambda *_: self.say(f"Copied {self.notes.get_selected_row().get_child().get_label()}"))
        self.add_action(copy)
        popover = Gtk.PopoverMenu(menu_model=menu, has_arrow=False)
        popover.set_parent(self.notes)

        def show(_, __, x, y):
            self.notes.select_row(self.notes.get_row_at_y(int(y)))
            place = Gdk.Rectangle()
            place.x, place.y = int(x), int(y)
            popover.set_pointing_to(place)
            popover.popup()

        click = Gtk.GestureClick(button=Gdk.BUTTON_SECONDARY)
        click.connect("pressed", show)
        self.notes.add_controller(click)

    def say(self, text):
        self.status.set_label(text)

    def choose(self, row):
        # GTK tells of every click, also on what is chosen already.
        if row and row != self.chosen:
            self.say(f"Chose {row.get_child().get_label()}")
        self.chosen = row

    def add_note(self):
        title = self.title.get_text()
        self.notes.insert(Gtk.Label(label=f"📌 {title}" if self.pinned.get_active() else title), self.count)
        self.count += 1
        self.title.set_text("")
        self.summarize()

    def delete_all(self):
        def answered(dialog, result):
            if dialog.choose_finish(result) == 0:
                return
            for _ in range(self.count):
                self.notes.remove(self.notes.get_row_at_index(0))
            self.count = 0
            self.summarize()

        question = Gtk.AlertDialog(message="Delete all notes?", buttons=["Cancel", "Delete"], cancel_button=0, modal=True)
        question.choose(self, None, answered)

    def summarize(self):
        color = COLORS[self.color.get_selected()].lower()
        self.summary.set_label(f"{self.count} notes, {color}, size {self.size.get_value():.0f}")


class Second(Gtk.Window):
    def __init__(self, first):
        super().__init__(title="Second", default_width=260, transient_for=first)
        name = named(Gtk.Entry(), "Name")
        ask = Gtk.Button(label="Ask")
        ask.connect("clicked", lambda _: first.say(f"The second window asked for {name.get_text()}"))
        inside = Gtk.Box(orientation=Gtk.Orientation.VERTICAL)
        inside.append(name)
        inside.append(ask)
        self.set_child(inside)


class App(Gtk.Application):
    def __init__(self):
        super().__init__(application_id="dev.everytest.Notes")

    def do_startup(self):
        Gtk.Application.do_startup(self)
        edit = Gio.Menu()
        edit.append("Select All", "win.select")
        edit.append("Delete All…", "win.delete")
        edit.append("Undo", "win.undo")
        bar = Gio.Menu()
        bar.append_submenu("Edit", edit)
        self.set_menubar(bar)
        self.set_accels_for_action("win.delete", ["<Control>d"])

    def do_activate(self):
        Notes(self).present()
        print("Notes is ready", flush=True)


if __name__ == "__main__":
    App().run()
