"""Compares how each flow that measure.py times leaves the web pages it was on, which a small script in each page tells the server.

    ends.py --workspaces MAESTRO/e2e/workspaces --maestro PATH --everytest PATH [--only TEXT]

No time is taken here. Every flow runs by itself with each tool. For each page that was open, in turn, the texts, the fields, what
the page stored and how far it was scrolled have to be the same at the end. A flow that leaves its pages as they were when they
opened proves nothing, and is named. It also says which browser each tool started, as the system tells it. Linux only.
"""

import argparse
import json
import os
import subprocess
import tempfile
import threading
import time
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

import compare
import measure
import server

# Pixels that a finger moves a page by are never quite the same twice.
ABOUT = 0.1
BLANK = "/blank.html"
# Flows that type something else every time.
RANDOM = {"random"}
# What starts a browser may be a script.
SHELLS = {"bash", "dash", "sh"}
TELLS = """<script>{
  const page = `${performance.timeOrigin} ${Math.random()}`;
  const send = navigator.sendBeacon.bind(navigator);
  let before, number = 0;
  const tell = () => {
    const fields = [...document.querySelectorAll("input, textarea, select")].map((field) => (/^(checkbox|radio)$/.test(field.type) ? field.checked : field.value));
    const state = { path: location.pathname + location.search + location.hash, title: document.title, text: document.body?.innerText ?? "", fields,
      stored: { ...localStorage }, session: { ...sessionStorage }, scrolled: Math.round(scrollY) };
    const now = JSON.stringify(state);
    if (now === before) return;
    before = now;
    send("/how-it-is", JSON.stringify({ page, number: number++, state }));
  };
  new MutationObserver(tell).observe(document, { subtree: true, childList: true, characterData: true, attributes: true });
  for (const kind of ["load", "input", "change", "scroll", "click", "pagehide"]) addEventListener(kind, () => setTimeout(tell));
  setInterval(tell, 50);
}</script>"""


class Told:
    """What the pages said since the last flow began."""

    pages = {}
    lock = threading.Lock()

    def take(self, said):
        with self.lock:
            page = self.pages.setdefault(said["page"], {})
            page[said["number"]] = said["state"]

    def ends(self):
        with self.lock:
            pages = [(page[min(page)], page[max(page)]) for page in self.pages.values()]
            self.pages.clear()
        return [ends for ends in pages if ends[0]["path"] != BLANK]


TOLD = Told()


class Listens:
    def do_POST(self):
        if self.path != "/how-it-is":
            return super().do_POST()
        TOLD.take(json.loads(self.rfile.read(int(self.headers["Content-Length"]))))
        self.send_response(204)
        self.end_headers()

    def page(self, content):
        content += TELLS.encode()
        self.send_response(200)
        self.send_header("Content-Type", "text/html")
        self.send_header("Content-Length", str(len(content)))
        self.end_headers()
        self.wfile.write(content)


class Ours(Listens, server.Echo):
    def do_GET(self):
        path = self.path.split("?")[0]
        if path == BLANK:
            return self.page(b"<!doctype html><title>Blank</title><p>Blank</p>")
        if path.endswith(".html"):
            return self.page((server.PAGES / Path(path).name).read_bytes())
        return self.answer()


class Theirs(Listens, SimpleHTTPRequestHandler):
    def do_GET(self):
        file = Path(self.translate_path(self.path))
        file = file / "index.html" if file.is_dir() else file
        if file.suffix == ".html" and file.exists():
            return self.page(file.read_bytes())
        return super().do_GET()

    def log_message(self, *_):
        pass


def browsers(until):
    """The programs that were started to be driven, by the paths that the system knows."""
    found = set()
    while not until.wait(0.1):
        for process in Path("/proc").glob("[0-9]*"):
            try:
                said = (process / "cmdline").read_bytes().split(b"\0")
                if any(part.startswith(b"--remote-debugging-") for part in said) and not any(part.startswith(b"--type=") for part in said):
                    program = os.readlink(process / "exe")
                    if Path(program).name not in SHELLS:
                        found.add(program)
            except OSError:
                continue
    return found


def is_same(one, other):
    far = [state["scrolled"] for state in (one, other)]
    return {**one, "scrolled": 0} == {**other, "scrolled": 0} and abs(far[0] - far[1]) <= ABOUT * max(far)


def difference(theirs, ours):
    if len(theirs) != len(ours):
        return f"Maestro opened {[end['path'] for _, end in theirs]}, EveryTest {[end['path'] for _, end in ours]}"
    # What is stored belongs to the site, and a page that is about to go may or may not hear that it changed.
    seen = [[{**end, "stored": end["stored"] if at == len(ends) else None} for at, (_, end) in enumerate(ends, 1)] for ends in (theirs, ours)]
    for one, other in zip(*seen):
        if not is_same(one, other):
            return "; ".join(f"{one['path']} {name}: Maestro {json.dumps(one[name])[:300]}, EveryTest {json.dumps(other[name])[:300]}" for name in one if one[name] != other[name])
    return None


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--workspaces", type=Path, required=True)
    parser.add_argument("--maestro", default="maestro")
    parser.add_argument("--everytest", default="everytest")
    parser.add_argument("--only", default="")
    parser.add_argument("--output", type=Path, default=Path("ends.json"))
    options = parser.parse_args()
    options.platform, options.device = "web", None
    fixtures = str(options.workspaces / "web" / "fixtures")
    for port, handler in ((compare.PORT, Ours), (measure.FIXTURES, lambda *given: Theirs(*given, directory=fixtures))):
        threading.Thread(target=ThreadingHTTPServer(("127.0.0.1", port), handler).serve_forever, daemon=True).start()
    done, looks = threading.Event(), {tool: set() for tool in measure.TOOLS}
    results = []
    print("| flow | its end |\n| --- | --- |")
    for group, flows, alone in measure.groups(options):
        if alone or "public" in group:
            continue
        for flow in flows:
            ends, said = {}, {}
            for tool, start in measure.TOOLS.items():
                with tempfile.TemporaryDirectory() as folder:
                    # Without it Maestro does not know that a flow which has no `url` is for the web.
                    blank = Path(folder, "blank.yaml")
                    blank.write_text(f"url: http://127.0.0.1:{compare.PORT}{BLANK}\n---\n- launchApp\n")
                    done.clear()
                    watch = threading.Thread(target=lambda: looks[tool].update(browsers(done)))
                    watch.start()
                    _, _, cases = start(options, [str(flow), str(blank)], folder)
                    done.set()
                    watch.join()
                time.sleep(0.5)
                ends[tool] = TOLD.ends()
                said[tool] = {name: why for name, (why, _) in (cases or {}).items() if name != "blank"}
            verdicts = [[why is None for why in cases.values()] for cases in said.values()]
            why = "the tools do not agree on it" if verdicts[0] != verdicts[1] or not verdicts[0] else difference(*ends.values())
            is_moved = any(first != last for first, last in ends["EveryTest"]) or len(ends["EveryTest"]) > 1
            state = "random" if why and flow.stem in RANDOM and verdicts[0] == verdicts[1] else "differs" if why else "same" if is_moved else "nothing to see"
            results.append({"group": group, "flow": flow.stem, "end": state, "why": why, "ends": ends, "said": said})
            print(f"| {flow.stem} | {state}{': ' + why.replace('|', '/') if why else ''} |".replace("\n", " "), flush=True)
            versions = {tool: {path: subprocess.run([path, "--version"], capture_output=True, text=True).stdout.strip() for path in paths} for tool, paths in looks.items()}
            options.output.write_text(json.dumps({"browsers": versions, "flows": results}, indent=1))
    print(f"\n{sum(result['end'] == 'same' for result in results)} of {len(results)} flows leave the same\n")
    for tool, found in versions.items():
        print(f"- {tool} started {', '.join(f'{path} ({version})' for path, version in found.items())}")


if __name__ == "__main__":
    main()
