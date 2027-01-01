#!/usr/bin/python3
"""The controls that Notes does not have: tabs, a tree, a table, a file dialog, and something to drag. Written with GTK 3."""
import gi

gi.require_version("Gdk", "3.0")
gi.require_version("Gtk", "3.0")
from gi.repository import Gdk, Gtk  # noqa: E402

TARGETS = [Gtk.TargetEntry.new("text/plain", 0, 0)]


def marked(widget, name, mark=None):
    about = widget.get_accessible()
    about.set_name(name)
    if mark:
        about.set_accessible_id(mark)
    return widget


def column(title, at):
    shown = Gtk.TreeViewColumn(title, Gtk.CellRendererText(), text=at)
    shown.set_min_width(120)
    return shown


def scrolled(inside):
    around = Gtk.ScrolledWindow(vexpand=True)
    around.add(inside)
    return around


class Workbench(Gtk.Window):
    def __init__(self):
        super().__init__(title="Workbench", default_width=520, default_height=420)
        self.status = Gtk.Label(label="Ready")
        self.status.get_accessible().set_accessible_id("status")
        self.packed = Gtk.Label(label="Nothing packed")
        self.packed.get_accessible().set_accessible_id("packed")
        tabs = Gtk.Notebook()
        for name, inside in (("Folders", self.folders()), ("Tools", self.tools()), ("Inputs", self.inputs()), ("Tray", self.tray())):
            tabs.append_page(inside, Gtk.Label(label=name))
        inside = Gtk.Box(orientation=Gtk.Orientation.VERTICAL)
        inside.add(self.menu())
        inside.add(tabs)
        inside.add(self.status)
        inside.add(self.packed)
        self.add(inside)
        self.connect("destroy", Gtk.main_quit)
        self.show_all()

    def menu(self):
        bench = Gtk.Menu()
        for name, act in (("Empty", lambda _: self.say("Emptied")), ("Open file…", lambda _: self.open_file())):
            item = Gtk.MenuItem(label=name)
            item.connect("activate", act)
            bench.append(item)
        more = Gtk.Menu()
        polish = Gtk.MenuItem(label="Polish")
        polish.connect("activate", lambda _: self.say("Polished"))
        more.append(polish)
        bench.append(Gtk.MenuItem(label="More", submenu=more))
        bar = Gtk.MenuBar()
        bar.append(Gtk.MenuItem(label="Bench", submenu=bench))
        return bar

    def folders(self):
        model = Gtk.TreeStore(str)
        iron = model.append(None, ["Iron"])
        model.append(iron, ["Nails"])
        model.append(None, ["Wood"])
        tree = marked(Gtk.TreeView(model=model, headers_visible=False), "Folders", "folders")
        tree.append_column(column("Folder", 0))
        tree.get_selection().connect("changed", lambda chosen: self.say_chosen("In", chosen))
        return scrolled(tree)

    def tools(self):
        model = Gtk.ListStore(str, str, bool)
        for tool in range(1, 201):
            model.append([f"Tool {tool}", f"{tool} g", False])
        tools = marked(Gtk.TreeView(model=model), "Tools", "tools")
        for at, title in enumerate(("Name", "Weight")):
            shown = column(title, at)
            shown.set_clickable(True)
            shown.connect("clicked", lambda _, title=title: self.say(f"Sorted by {title}"))
            tools.append_column(shown)
        weight = shown.get_cells()[0]
        weight.set_property("editable", True)
        weight.connect("edited", lambda _, path, text: self.weigh(model[path], text))
        packed = Gtk.CellRendererToggle()
        packed.connect("toggled", lambda _, path: self.pack(model, model[path]))
        tools.append_column(Gtk.TreeViewColumn("Packed", packed, active=2))
        tools.get_selection().connect("changed", lambda chosen: self.say_chosen("Chose", chosen))
        tools.connect("row-activated", lambda _, path, __: self.say(f"Opened {model[path][0]}"))
        lend = Gtk.MenuItem(label="Lend out")
        lend.connect("activate", lambda _: self.say_chosen("Lent out", tools.get_selection()))
        menu = Gtk.Menu()
        menu.append(lend)
        menu.show_all()
        menu.attach_to_widget(tools)
        tools.connect("button-press-event", lambda _, event: event.button == 3 and menu.popup_at_pointer(event) and False)
        self.shelf = scrolled(tools)
        return self.shelf

    def weigh(self, tool, weight):
        tool[1] = weight
        self.say(f"{tool[0]} weighs {weight}")

    def pack(self, tools, tool):
        tool[2] = not tool[2]
        self.packed.set_label("Packed " + ", ".join(name for name, _, is_packed in tools if is_packed))

    def inputs(self):
        inside = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=6)
        oak = Gtk.RadioButton(label="Oak")
        pine = Gtk.RadioButton(label="Pine", group=oak)
        pine.connect("toggled", lambda _: self.say("Made of pine" if pine.get_active() else "Made of oak"))
        count = marked(Gtk.SpinButton.new_with_range(0, 50, 1), "Count", "count")
        count.connect("value-changed", lambda _: self.say(f"Count {count.get_value_as_int()}"))
        secret = marked(Gtk.Entry(visibility=False), "Secret")
        wood = marked(Gtk.ComboBoxText(), "Wood")
        for name in ("Oak", "Pine", "Ash"):
            wood.append_text(name)
        wood.connect("changed", lambda _: self.say(f"Wood {wood.get_active_text()}"))
        on = marked(Gtk.Switch(halign=Gtk.Align.START), "Light")
        on.connect("notify::active", lambda *_: self.say("Light on" if on.get_active() else "Light off"))
        self.letter = marked(Gtk.TextView(), "Letter", "letter")
        for part in (oak, pine, count, secret, wood, on, scrolled(self.letter)):
            inside.add(part)
        return inside

    def tray(self):
        inside = Gtk.Box(spacing=40, margin=20)
        card = Gtk.EventBox()
        card.add(Gtk.Label(label="Card"))
        card.drag_source_set(Gdk.ModifierType.BUTTON1_MASK, TARGETS, Gdk.DragAction.COPY)
        card.connect("drag-data-get", lambda _, __, data, ___, ____: data.set_text("Card", -1))
        tray = Gtk.EventBox()
        tray.add(Gtk.Label(label="Drop here"))
        tray.drag_dest_set(Gtk.DestDefaults.ALL, TARGETS, Gdk.DragAction.COPY)
        tray.connect("drag-data-received", lambda _, __, ___, ____, data, _____, ______: self.say(f"Dropped {data.get_text()}"))
        inside.add(card)
        inside.add(tray)
        return inside

    def open_file(self):
        dialog = Gtk.FileChooserDialog(title="Choose a drawing", transient_for=self, modal=True)
        dialog.add_buttons("Cancel", Gtk.ResponseType.CANCEL, "Open", Gtk.ResponseType.OK)
        chosen = dialog.run() == Gtk.ResponseType.OK
        self.say(f"Opened {dialog.get_filename().rpartition('/')[2]}" if chosen else "Nothing chosen")
        dialog.destroy()

    def say(self, text):
        self.status.set_label(text)

    def say_chosen(self, what, selection):
        model, row = selection.get_selected()
        if row:
            self.say(f"{what} {model[row][0]}")


if __name__ == "__main__":
    Workbench()
    Gtk.main()
