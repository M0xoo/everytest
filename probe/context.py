# Which way of making a context stops.
import sys, time, gi
gi.require_version('Gtk', '3.0'); gi.require_version('WebKit2', '4.1')
from gi.repository import Gtk, WebKit2
started = time.time()
made = WebKit2.WebContext.new_ephemeral() if sys.argv[1] == 'ephemeral' else WebKit2.WebContext.get_default()
print(f'## context {sys.argv[1]} after ms:', round((time.time() - started) * 1000), flush=True)
