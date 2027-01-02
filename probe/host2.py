# A host that does what it is told, one line of JSON at a time.
import gi, json, sys, threading, time, traceback
gi.require_version('Gdk', '3.0'); gi.require_version('Gtk', '3.0'); gi.require_version('WebKit2', '4.1')
from gi.repository import Gdk, Gtk, WebKit2, GLib
say = lambda kind, **more: print('@' + json.dumps({'kind': kind, **more}), flush=True)
views = {}; waiting = {}
EARLY = "window.ours = 1; window.tell = (value) => window.webkit.messageHandlers.us.postMessage(value)"
def dress(name, view, context):
    view.get_settings().set_enable_developer_extras(True)
    window = Gtk.OffscreenWindow(); window.set_default_size(800, 600); window.add(view); window.show_all()
    views[name] = (view, context)
    view.connect('script-dialog', lambda v, d: dialog(name, d))
    view.connect('run-file-chooser', lambda v, r: (r.select_files(['/etc/hostname']), say('chooser', view=name, many=r.get_select_multiple()), True)[-1])
    view.connect('permission-request', lambda v, r: (r.allow(), say('permission', view=name, of=type(r).__name__), True)[-1])
    view.connect('create', lambda v, action: popup(name, v, action))
    view.connect('close', lambda v: say('close', view=name))
    view.connect('load-failed', lambda v, e, uri, error: (say('load failed', view=name, uri=uri, error=error.message), False)[-1])
    view.connect('load-changed', lambda v, e: e == WebKit2.LoadEvent.FINISHED and say('loaded', view=name, uri=v.get_uri()))
def dialog(name, d):
    waiting[name] = d.ref() or d
    say('dialog', view=name, text=d.get_message())
    return True
def popup(name, opener, action):
    made = WebKit2.WebView.new_with_related_view(opener)
    dress(name + '+', made, None)
    say('popup', view=name + '+', uri=action.get_request().get_uri(), gesture=action.is_user_gesture())
    return made
def download(context, d):
    d.connect('decide-destination', lambda d, name: (d.set_destination('file:///tmp/got-' + name), say('decide', name=name), True)[-1])
    d.connect('finished', lambda d: say('downloaded', to=d.get_destination()))
    d.connect('failed', lambda d, e: say('download failed', error=e.message))
def event(view, kind, device):
    made = Gdk.Event.new(kind); seat = Gdk.Display.get_default().get_default_seat()
    made.set_device(seat.get_pointer() if device == 'pointer' else seat.get_keyboard())
    return made
def do(m):
    what, name = m['do'], m.get('view')
    if what == 'open':
        context = WebKit2.WebContext.new_ephemeral()
        if m.get('languages'): context.set_preferred_languages(m['languages'])
        context.connect('download-started', download)
        manager = WebKit2.UserContentManager()
        manager.connect('script-message-received::us', lambda _, r: say('told', view=name, value=r.get_js_value().to_string()))
        manager.register_script_message_handler_in_world('us', 'ours')
        manager.add_script(WebKit2.UserScript.new_for_world(EARLY, WebKit2.UserContentInjectedFrames.ALL_FRAMES, WebKit2.UserScriptInjectionTime.START, 'ours', None, None))
        dress(name, WebKit2.WebView(web_context=context, user_content_manager=manager), context)
    view, context = views[name]
    if what == 'load': view.load_uri(m['uri'])
    if what == 'focus':
        view.grab_focus(); made = Gdk.Event.new(Gdk.EventType.FOCUS_CHANGE)
        made.focus_change.window = view.get_window(); made.focus_change.in_ = 1
        say('focus sent', answer=view.send_focus_change(made))
    if what == 'text': view.get_input_method_context().emit('committed', m['text'])
    if what == 'click':
        for kind in (Gdk.EventType.MOTION_NOTIFY, Gdk.EventType.BUTTON_PRESS, Gdk.EventType.BUTTON_RELEASE):
            made = event(view, kind, 'pointer'); at = made.motion if kind == Gdk.EventType.MOTION_NOTIFY else made.button
            at.window = view.get_window(); at.x = at.x_root = m['x']; at.y = at.y_root = m['y']
            if kind != Gdk.EventType.MOTION_NOTIFY: at.button = 1
            view.event(made)
    if what == 'answer': d = waiting.pop(name); d.confirm_set_confirmed(True); d.close()
    if what == 'offline':
        settings = WebKit2.NetworkProxySettings.new('http://127.0.0.1:9', None) if m['on'] else None
        mode = WebKit2.NetworkProxyMode.CUSTOM if m['on'] else WebKit2.NetworkProxyMode.NO_PROXY
        owner = context if hasattr(context, 'set_network_proxy_settings') else context.get_website_data_manager()
        owner.set_network_proxy_settings(mode, settings)
    if what == 'shut': view.get_toplevel().destroy(); del views[name]
def heard(line):
    started = time.time()
    try: do(json.loads(line)); say('done', of=line.strip()[:60], ms=round((time.time() - started) * 1000, 1))
    except Exception: say('FAILED', of=line.strip(), why=traceback.format_exc()[-500:])
    return False
def listen():
    for line in sys.stdin: GLib.idle_add(heard, line)
    GLib.idle_add(Gtk.main_quit)
threading.Thread(target=listen, daemon=True).start()
say('ready')
Gtk.main()
