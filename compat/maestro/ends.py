"""Compares how each flow that measure.py times leaves the web pages it was on, which a small script in each page tells the server.

    ends.py --workspaces MAESTRO/e2e/workspaces --maestro PATH --everytest PATH [--only TEXT]

No time is taken here. Every flow runs by itself with each tool. For each page that was open, in turn, the texts, the fields, what
the page stored, how far it was scrolled and what was clicked, pressed, touched and switched to dark have to be the same at the end.
A flow that only looks has opened the same page and done nothing to it in both; whether it looks well is what effects.py shows.
What is in a frame of another site cannot be read here, so such a flow proves nothing. It also says which browser each tool started, as the system tells it. Linux only.
"""

import argparse
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import threading
import time
from collections import Counter
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

import compare
import measure
import server

# Pixels that a finger moves a page by are never quite the same twice.
ABOUT = 0.1
BLANK = "/blank.html"
# Flows that type something else every time, and what each of the texts has to be like: as many letters, and of that kind.
WORDS = r"[A-Z][\w .,'()-]{2,}"
RANDOM = {"random": [r"[a-z]{12}", WORDS, WORDS, WORDS, r"[a-z][\w ]{2,}"]}
# What starts a browser may be a script.
SHELLS = {"bash", "dash", "sh"}
TELLS = """<script>{
  const page = `${performance.timeOrigin} ${Math.random()}`;
  const send = navigator.sendBeacon.bind(navigator);
  const did = [], typed = [], last = new Map();
  let before, number = 0;
  const tell = () => {
    const fields = [...document.querySelectorAll("input, textarea, select")].map((field) => (/^(checkbox|radio)$/.test(field.type) ? field.checked : field.value));
    const state = { path: location.pathname + location.search + location.hash, title: document.title, text: document.body?.innerText ?? "", fields,
      stored: { ...localStorage }, session: { ...sessionStorage }, scrolled: Math.round(scrollY), did, typed: [...typed, ...last.values()].filter(Boolean),
      foreign: [...document.querySelectorAll("iframe")].filter((frame) => !frame.contentDocument).length };
    const now = JSON.stringify(state);
    if (now === before) return;
    before = now;
    send("/how-it-is", JSON.stringify({ page, number: number++, state }));
  };
  new MutationObserver(tell).observe(document, { subtree: true, childList: true, characterData: true, attributes: true });
  for (const kind of ["load", "input", "change", "scroll", "click"]) addEventListener(kind, () => setTimeout(tell));
  addEventListener("pagehide", tell);
  const note = (kind, about) => (did.push([kind, ...about].join(" ")), setTimeout(tell));
  const named = ({ target }) => target.id || target.localName || "page";
  for (const kind of ["click", "dblclick", "contextmenu"]) addEventListener(kind, (event) => note(kind, [named(event), event.detail]), true);
  for (const kind of ["touchstart", "touchend"]) addEventListener(kind, (event) => note(kind, [named(event)]), true);
  addEventListener("keydown", (event) => note("key", [event.key]), true);
  matchMedia("(prefers-color-scheme: dark)").addEventListener("change", ({ matches }) => note(matches ? "dark" : "light", []));
  // A text is whole when the next letter to go is taken out of it.
  addEventListener("input", ({ target }) => {
    const was = target.was ?? "", is = String(target.value ?? ""), isShrinking = is.length < was.length;
    if (isShrinking && !target.isShrinking) typed.push(was);
    Object.assign(target, { was: is, isShrinking });
    last.set(target, isShrinking ? "" : is);
  }, true);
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


def without_chance(ends, wanted):
    """What the pages say but for the texts by chance, and what is wrong with those."""
    texts = [text for _, end in ends for text in end["typed"]]
    wrong = len(texts) != len(wanted) or [text for text, like in zip(texts, wanted) if not re.fullmatch(like, text)]
    fields = [field for _, end in ends for field in end["fields"]]
    if wrong or texts[-1] not in fields:
        return ends, f"typed {json.dumps(texts)}, and the fields have {json.dumps(fields)}"
    left = {"text": None, "fields": None, "typed": None}
    return [(first, {**end, **left, "did": [did for did in end["did"] if not did.startswith("key ")]}) for first, end in ends], None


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
                    # Given files, Maestro only knows of the pictures that are named beside them.
                    for picture in flow.parent.glob("parts/*.png"):
                        shutil.copy(picture, folder)
                    watch = threading.Thread(target=lambda: looks[tool].update(browsers(done)))
                    watch.start()
                    told, _, cases = start(options, [str(flow), folder], folder)
                    done.set()
                    watch.join()
                if cases is None:
                    print(f"{tool} did not take {flow.name}: {(told.stdout + told.stderr)[-1500:]}", file=sys.stderr, flush=True)
                time.sleep(0.5)
                ends[tool] = TOLD.ends()
                said[tool] = {name: why for name, (why, _) in (cases or {}).items() if name != "blank"}
            verdicts = [[why is None for why in cases.values()] for cases in said.values()]
            compared = ends
            if verdicts[0] != verdicts[1] or not verdicts[0]:
                why = "the tools do not agree on it"
            elif flow.stem in RANDOM:
                known = {tool: without_chance(told, RANDOM[flow.stem]) for tool, told in ends.items()}
                wrong = [f"{tool} {said}" for tool, (_, said) in known.items() if said]
                compared = {tool: told for tool, (told, _) in known.items()}
                why = "; ".join(wrong) or difference(*compared.values())
            else:
                why = difference(*ends.values())
            pages = ends["EveryTest"]
            is_moved = len(pages) > 1 or any(first != last for first, last in pages)
            is_foreign = any(last["foreign"] for _, last in pages)
            state = "differs" if why else "cannot be read" if is_foreign else "same" if is_moved else "only looks" if pages else "no page"
            results.append({"group": group, "flow": flow.stem, "end": state, "why": why, "ends": ends, "said": said})
            print(f"| {flow.stem} | {state}{': ' + why.replace('|', '/') if why else ''} |".replace("\n", " "), flush=True)
            versions = {tool: {path: subprocess.run([path, "--version"], capture_output=True, text=True).stdout.strip() for path in paths} for tool, paths in looks.items()}
            options.output.write_text(json.dumps({"browsers": versions, "flows": results}, indent=1))
    counts = Counter(result["end"] for result in results)
    print(f"\nOf {len(results)} flows: {', '.join(f'{count} {end}' for end, count in counts.items())}\n")
    for tool, found in versions.items():
        print(f"- {tool} started {', '.join(f'{path} ({version})' for path, version in found.items())}")


if __name__ == "__main__":
    main()
