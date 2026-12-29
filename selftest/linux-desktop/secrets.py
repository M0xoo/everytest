#!/usr/bin/python3
"""A field for a name and one for a password, made with the toolkit that is asked for: gtk3, gtk4 or qt."""
import sys


def gtk(version):
    import gi

    gi.require_version("Gtk", version)
    from gi.repository import GLib, Gtk

    told = Gtk.Label(label="0 letters")
    if version == "3.0":
        name, secret = Gtk.Entry(), Gtk.Entry(visibility=False)
        for field, called in ((name, "Name"), (secret, "Secret")):
            field.get_accessible().set_name(called)
    else:
        Gtk.init()
        name, secret = Gtk.Entry(), Gtk.PasswordEntry()
        for field, called in ((name, "Name"), (secret, "Secret")):
            field.update_property([Gtk.AccessibleProperty.LABEL], [called])
    secret.connect("changed", lambda _: told.set_label(f"{len(secret.get_text())} letters"))
    inside = Gtk.Box(orientation=Gtk.Orientation.VERTICAL)
    window = Gtk.Window(title="Secrets")
    for part in (name, secret, told):
        inside.add(part) if version == "3.0" else inside.append(part)
    if version == "3.0":
        window.add(inside)
        window.show_all()
    else:
        window.set_child(inside)
        window.present()
    GLib.MainLoop().run()


def qt():
    from PyQt6.QtWidgets import QApplication, QLabel, QLineEdit, QVBoxLayout, QWidget

    app = QApplication(sys.argv)
    window, name, secret, told = QWidget(), QLineEdit(), QLineEdit(), QLabel("0 letters")
    name.setAccessibleName("Name")
    secret.setAccessibleName("Secret")
    secret.setEchoMode(QLineEdit.EchoMode.Password)
    secret.textChanged.connect(lambda text: told.setText(f"{len(text)} letters"))
    inside = QVBoxLayout(window)
    for part in (name, secret, told):
        inside.addWidget(part)
    window.show()
    app.exec()


{"gtk3": lambda: gtk("3.0"), "gtk4": lambda: gtk("4.0"), "qt": qt}[sys.argv[1]]()
