# A program of our own around WebKitGTK: what the library gives a host, and its inspector switched on.
import gi, sys, time, faulthandler
faulthandler.dump_traceback_later(12)
gi.require_version('Gdk', '3.0'); gi.require_version('Gtk', '3.0'); gi.require_version('WebKit2', '4.1')
from gi.repository import Gdk, Gtk, WebKit2, GLib, Gio
base = sys.argv[1]
show = lambda name, value: print(f'## host {name}: {value}', flush=True)
started = time.time()
views = []
def view(**more):
    show('view', len(views))
    context = WebKit2.WebContext.new_ephemeral()
    show('context', 'made')
    made = WebKit2.WebView(web_context=context, **more)
    show('view', 'made')
    settings = made.get_settings(); settings.set_enable_developer_extras(True)
    window = Gtk.OffscreenWindow() if len(views) else Gtk.Window()
    window.set_default_size(1280, 720); window.add(made); window.show_all(); views.append(made)
    return made
one, two = view(), view()
show('views made after ms', round((time.time() - started) * 1000))
for who, v in (('one', one), ('two', two)):
    v.connect('load-failed', lambda *a: show('load failed', a[2:]))
    v.connect('web-process-terminated', lambda _, why: show('web process ended', why))
two.connect('script-dialog', lambda v, d: (show('dialog', (d.get_dialog_type().value_nick, d.get_message())), d.confirm_set_confirmed(True), True)[-1])
def ran(v, result, name):
    try: show(name, v.evaluate_javascript_finish(result).to_string())
    except Exception as error: show(name + ' FAILED', error)
def run(v, script, world, name): v.evaluate_javascript(script, -1, world, None, None, ran, name)
def loaded(v, event):
    if event != WebKit2.LoadEvent.FINISHED: return
    who = 'one' if v is one else 'two'
    show(f'{who} loaded after ms', round((time.time() - started) * 1000))
    run(v, 'const before = document.cookie; document.cookie = "who=' + who + '"; before + "|" + document.cookie + "|" + innerWidth + document.visibilityState', None, f'{who} cookies')
    run(v, 'window.mine = 1; document.title + typeof window.theirs', 'ours', f'{who} world of our own')
    if v is two: run(v, 'String(confirm("sure?"))', None, 'confirm')
    v.get_snapshot(WebKit2.SnapshotRegion.FULL_DOCUMENT, WebKit2.SnapshotOptions.TRANSPARENT_BACKGROUND, None, lambda s, r: show(f'{who} picture', (lambda p: (p.get_width(), p.get_height()))(s.get_snapshot_finish(r))))
def pointer(v, kind, x, y):
    event = Gdk.Event.new(kind)
    at = event.motion if kind == Gdk.EventType.MOTION_NOTIFY else event.button
    at.window = v.get_window(); at.send_event = False; at.time = 0; at.x = at.x_root = x; at.y = at.y_root = y
    if at is not event.motion and kind != Gdk.EventType.MOTION_NOTIFY: at.button = 1
    event.set_device(Gdk.Display.get_default().get_default_seat().get_pointer())
    v.event(event)
def key(v, kind, value):
    event = Gdk.Event.new(kind)
    event.key.window = v.get_window(); event.key.send_event = False; event.key.time = 0; event.key.keyval = value
    event.set_device(Gdk.Display.get_default().get_default_seat().get_keyboard())
    v.event(event)
def touch_it(v, who):
    run(v, "document.body.insertAdjacentHTML('beforeend', '<br><input id=i>'); for (const n of ['mousemove','mousedown','click','keydown','input']) addEventListener(n, (e) => (window.heard ??= []).push(n + e.isTrusted + (e.key ?? '')), true); document.getElementById('i').focus(); 0", None, who + ' listens')
    def go():
        try:
            v.grab_focus()
            pointer(v, Gdk.EventType.MOTION_NOTIFY, 50, 20)
            for value in (Gdk.KEY_a, Gdk.KEY_eacute): key(v, Gdk.EventType.KEY_PRESS, value); key(v, Gdk.EventType.KEY_RELEASE, value)
            pointer(v, Gdk.EventType.BUTTON_PRESS, 50, 20); pointer(v, Gdk.EventType.BUTTON_RELEASE, 50, 20)
        except Exception as error: show(who + ' input FAILED', error)
        GLib.timeout_add(400, lambda: run(v, "String(window.heard) + '|' + document.getElementById('i').value + '|' + document.getElementById('b').textContent + '|' + document.hasFocus()", None, who + ' heard'))
    GLib.timeout_add(200, go)
GLib.timeout_add(2500, lambda: touch_it(one, 'one')); GLib.timeout_add(3300, lambda: touch_it(two, 'two'))
for v in views: v.connect('load-changed', loaded); v.load_uri(base + '/a')
GLib.timeout_add_seconds(60, Gtk.main_quit)
faulthandler.cancel_dump_traceback_later()
Gtk.main()
