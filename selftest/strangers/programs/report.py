#!/usr/bin/env python3
"""A report for EveryTest: one HTML file without scripts, for mail programs."""
import base64
import json
import os
import re
import sys
import tempfile
from datetime import datetime
from html import escape

HELLO = {
    "name": "html",
    "version": "1.0.0",
    "protocol": 1,
    "kinds": ["report"],
    "options": [
        {"name": "file", "description": "Where to write the page. report.html if left out"},
        {"name": "title", "description": "The title of the page. Test report if left out"},
    ],
    "actions": [
        {"name": name, "description": description}
        for name, description in [
            ("run", "Learns the branch and the commit"),
            ("found", "Learns which tests there are"),
            ("began", "Counts the tries"),
            ("step_began", "Lists the steps"),
            ("step_ended", "Knows how long a step took"),
            ("seen", "Shows what was on the screen"),
            ("ended", "Hears how a try went"),
            ("printed", "Shows what was printed"),
            ("finished", "Writes the page"),
        ]
    ],
}
PICTURES = ("image/png", "image/jpeg", "image/gif", "image/webp")
# In the order of the summary: what it is called, and its colour.
OUTCOMES = {
    "failed": ("Failed", "#b3261e"),
    "flaky": ("Passed at a later try", "#8a5a00"),
    "aside": ("Failed, set aside", "#8a5a00"),
    "expected": ("Failed as expected", "#3d5a80"),
    "skipped": ("Skipped", "#5f6368"),
    "missed": ("Did not run", "#5f6368"),
    "passed": ("Passed", "#1e6b34"),
}
STYLE = """
body{font:15px/1.5 -apple-system,'Segoe UI',Arial,sans-serif;color:#202124;background:#fff;max-width:960px;margin:0 auto;padding:24px}
h1{font-size:24px;margin:0 0 4px}h2{font-size:19px;margin:36px 0 8px}h3{font-size:16px;margin:24px 0 6px}
.test{border-top:1px solid #dadce0;padding:10px 0}.name{font-weight:600}.quiet{color:#5f6368}
pre{font:13px/1.45 Menlo,Consolas,monospace;background:#f6f7f8;padding:10px;margin:6px 0;white-space:pre-wrap;overflow-wrap:anywhere}
ul{margin:4px 0;padding-left:22px}img{display:block;max-width:100%;height:auto;border:1px solid #dadce0;margin:4px 0}
summary{cursor:pointer}.try{margin:6px 0 6px 16px}
"""


class Problem(Exception):
    def __init__(self, message, code="invalid"):
        super().__init__(message)
        self.code = code


def plain(value):
    """Any value as text, without colours of a terminal and unprintable characters."""
    if value is None:
        return ""
    if isinstance(value, dict) and value.get("message"):
        value = value["message"]
    if not isinstance(value, str):
        value = json.dumps(value, ensure_ascii=False)
    value = re.sub(r"\x1b\[[0-?]*[ -/]*[@-~]", "", value)
    return re.sub(r"[\x00-\x08\x0b-\x1f\x7f\ud800-\udfff]", "", value)


def h(value):
    return escape(plain(value))


def pre(value):
    return f"<pre>{h(value)}</pre>"


def took(ms):
    if ms is None:
        return "still going at the end"
    if ms < 1000:
        return f"{ms:.0f} ms"
    return f"{ms / 1000:.1f} s" if ms < 60000 else f"{int(ms // 60000)} min {ms % 60000 / 1000:.0f} s"


def went_wrong(end):
    return end.get("is_failure", end.get("status") not in ("passed", "skipped"))


class Try:
    def __init__(self):
        self.steps, self.printed, self.views, self.attachments = {}, [], [], []
        self.end = None


class Page:
    def __init__(self, params):
        options = params.get("options") or {}
        self.name, self.heading = options.get("file", "report.html"), options.get("title", "Test report")
        if not isinstance(self.name, str) or not self.name:
            raise Problem("`file` has to be the name of a file, such as report.html")
        self.directory = params.get("directory") or "."
        self.path = os.path.join(self.directory, self.name)
        self.about, self.tests, self.tries = {}, {}, {}
        self.is_written = False

    # What happens in the run

    def run(self, params):
        self.about = params

    def found(self, params):
        for test in params["tests"]:
            self.tests[test["id"]] = test

    def current(self, params):
        tries = self.tries.setdefault(params["test"], [])
        if not tries:
            tries.append(Try())
        return tries[-1]

    def began(self, params):
        self.tries.setdefault(params["test"], []).append(Try())

    def step_began(self, params):
        self.current(params).steps[params["step"]] = dict(params)

    def step_ended(self, params):
        step = self.current(params).steps.get(params["step"])
        if step is not None:
            step.update(duration=params.get("duration"), error=params.get("error"))

    def seen(self, params):
        self.current(params).views.append(params.get("view") or {})

    def printed_(self, params):
        # Without a test it can be what another report prints, such as `list`.
        if params.get("test"):
            self.current(params).printed.append(plain(params.get("text")))

    def ended(self, params):
        one = self.current(params)
        one.end = params
        # A later test may remove a file, so pictures are read now.
        one.attachments = [self.attachment(a, params["status"] != "passed" or went_wrong(params))
                           for a in params.get("attachments") or []]

    def attachment(self, a, is_shown):
        name, kind = h(a.get("name")), a.get("content_type") or ""
        where = h(a.get("path") or "not in a file")
        if not is_shown or not (kind in PICTURES or kind.startswith("text/")):
            return f"<p class=quiet>{name} ({h(kind)}): {where}</p>"
        try:
            if a.get("body") is not None:
                data = base64.b64decode(a["body"])
            else:
                with open(os.path.join(self.directory, a["path"]), "rb") as file:
                    data = file.read()
        except (OSError, ValueError, KeyError) as error:
            return f"<p>{name} could not be read: {h(str(error))}</p>"
        if kind in PICTURES:
            return f'<p>{name}<img alt="{name}" src="data:{kind};base64,{base64.b64encode(data).decode()}"></p>'
        return f"<p>{name}</p>{pre(data[:20000].decode('utf-8', 'replace'))}"

    def finished(self, params):
        self.save(params)
        return {"lines": [f"html: {self.name}"], "files": [self.name]}

    def close(self):
        if not self.is_written and self.tests:
            self.save({"passed": False, "problem": "The run was cut short, so this is not all of it."})

    # The page

    def outcome(self, test):
        ends = [one.end for one in self.tries.get(test, []) if one.end]
        if not ends:
            return "missed"
        last = ends[-1]
        if last.get("is_aside"):
            return "aside"
        if went_wrong(last):
            return "failed"
        if last["status"] == "skipped":
            return "skipped"
        if any(went_wrong(end) for end in ends[:-1]):
            return "flaky"
        return "passed" if last["status"] == "passed" else "expected"

    def title(self, test):
        known = self.tests[test]
        title = " › ".join(plain(t) for t in known.get("titles") or [test])
        if known.get("project"):
            title = f"[{plain(known['project'])}] {title}"
        return title + (f" (round {known['round'] + 1})" if known.get("round") else "")

    def reasons(self, one):
        end, out = one.end, []
        for error in end.get("errors") or []:
            out.append(pre(error.get("message")))
            if error.get("file"):
                out.append(f"<p class=quiet>{h(error['file'])}:{h(error.get('line'))}</p>")
            if error.get("snippet"):
                out.append(pre(error["snippet"]))
        if not end.get("errors") and went_wrong(end):
            out.append("<p>It was expected to fail, and passed.</p>" if end["status"] == "passed"
                       else f"<p>It ended as {h(end['status'])}, without a message.</p>")
        for error in end.get("page_errors") or []:
            out.append(f"<p>Error in the page:</p>{pre(error)}")
        for view in one.views:
            place = " ".join(filter(None, (h(view.get("title")), h(view.get("url")))))
            out.append(f"<p>On the screen then ({h(view.get('name') or 'page')}): {place}</p>")
            if view.get("similar"):
                out.append("<p>What it looked for was not there. The closest:</p>"
                           + pre("\n".join(plain(s) for s in view["similar"])))
            out.append(pre("\n".join(plain(line) for line in view.get("lines") or [])))
        return "".join(out) + "".join(one.attachments)

    def steps(self, steps, parent=None):
        out = []
        for number, step in steps.items():
            above = step.get("parent")
            if (above if above in steps else None) != parent:
                continue
            bad = f" <b>failed</b>{pre(step['error'])}" if step.get("error") else ""
            out.append(f"<li>{h(step.get('title'))} <span class=quiet>{took(step.get('duration'))}</span>{bad}"
                       f"{self.steps(steps, number)}</li>")
        return f"<ul>{''.join(out)}</ul>" if out else ""

    def entry(self, test, number):
        kind, tries, known = self.outcome(test), self.tries.get(test, []), self.tests[test]
        word, colour = OUTCOMES[kind]
        out = [f'<div class=test id="t{number}"><b style="color:{colour}">{word}</b> '
               f'<span class=name>{h(self.title(test))}</span> <span class=quiet>line {h(known.get("line"))}']
        if tries:
            total = sum((one.end or {}).get("duration") or 0 for one in tries)
            out.append(f" · {took(total)} · {len(tries)} {'try' if len(tries) == 1 else 'tries'}")
        out.append("</span>")
        for note in (tries[-1].end or {}).get("annotations") or [] if tries else []:
            out.append(f"<p class=quiet>{h(note.get('type'))}: {h(note.get('description') or 'no reason given')}</p>")
        for index, one in enumerate(tries):
            end = one.end or {}
            out.append("<div class=try>")
            if len(tries) > 1 or not one.end:
                out.append(f"<p>Try {index + 1}: {h(end.get('status') or 'cut short')}, {took(end.get('duration'))}</p>")
            if kind == "failed" and one is tries[-1]:
                out.append(f'<p><a href="#why{number}">Why it failed</a></p>')
            elif one.end:
                out.append(self.reasons(one))
            if one.steps:
                out.append(f"<details open><summary>Steps</summary>{self.steps(one.steps)}</details>")
            if one.printed:
                out.append(f"<p>Printed:</p>{pre(''.join(one.printed))}")
            out.append("</div>")
        return "".join(out) + "</div>"

    def page(self, run):
        order = sorted(self.tests, key=lambda t: (self.tests[t].get("file") or "", self.tests[t].get("line") or 0))
        kinds = {test: self.outcome(test) for test in order}
        numbers = {test: n for n, test in enumerate(order, 1)}
        counts = [f'<b style="color:{colour}">{list(kinds.values()).count(kind)} {word.lower()}</b>'
                  for kind, (word, colour) in OUTCOMES.items() if kind in kinds.values()]
        about = [h(self.about[key]) for key in ("project", "branch", "commit") if self.about.get(key)]
        if self.about.get("started"):
            about.append(datetime.fromtimestamp(self.about["started"] / 1000).strftime("%Y-%m-%d %H:%M"))
        if run.get("duration") is not None:
            about.append(took(run["duration"]))
        out = [f'<!DOCTYPE html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width">'
               f"<title>{h(self.heading)}</title><style>{STYLE}</style></head><body><h1>{h(self.heading)}: "
               f"{'passed' if run.get('passed') else 'failed'}</h1><p>{' · '.join(counts) or 'No tests'}</p>"]
        if about:
            out.append(f"<p class=quiet>{' · '.join(about)}</p>")
        if run.get("problem"):
            out.append(f"<h2>The run had a problem</h2>{pre(run['problem'])}")
        if "failed" in kinds.values():
            out.append("<h2>What failed, and why</h2>")
        for test in order:
            if kinds[test] == "failed":
                last = [one for one in self.tries[test] if one.end][-1]
                known = self.tests[test]
                out.append(f'<div class=test id="why{numbers[test]}"><p class=name>{h(self.title(test))}</p>'
                           f"<p class=quiet>{h(known.get('file'))}:{h(known.get('line'))} · "
                           f'<a href="#t{numbers[test]}">tries and steps</a></p>{self.reasons(last)}</div>')
        if order:
            out.append("<h2>Every test</h2>")
        file = object()
        for test in order:
            if self.tests[test].get("file") != file:
                file = self.tests[test].get("file")
                out.append(f"<h3>{h(file)}</h3>")
            out.append(self.entry(test, numbers[test]))
        return "".join(out) + "</body></html>\n"

    def save(self, run):
        text, draft = self.page(run), None
        folder = os.path.dirname(self.path) or "."
        try:
            os.makedirs(folder, exist_ok=True)
            # Written beside it and moved, so nobody ever reads half a page.
            handle, draft = tempfile.mkstemp(dir=folder, prefix=".report-")
            with os.fdopen(handle, "w", encoding="utf-8") as file:
                file.write(text)
            os.chmod(draft, 0o644)
            os.replace(draft, self.path)
        except OSError as error:
            if draft and os.path.exists(draft):
                os.remove(draft)
            raise Problem(f"cannot write {self.name}: {error.strerror}. Set `file` in the config to another place")
        self.is_written = True


EVENTS = {"run": Page.run, "found": Page.found, "began": Page.began, "step_began": Page.step_began,
          "step_ended": Page.step_ended, "seen": Page.seen, "ended": Page.ended, "printed": Page.printed_,
          "finished": Page.finished}
sessions = {}


def answer(request):
    method, params = request.get("method"), request.get("params") or {}
    if method == "hello":
        return HELLO
    if method == "open":
        sessions[request["id"]] = Page(params)
        return request["id"]
    if method == "call":
        event = EVENTS.get(request.get("action"))
        if not event:
            raise Problem(f"this report does not know {request.get('action')}", "unsupported")
        return event(sessions[request["session"]], params)
    if method == "close" and request.get("session") in sessions:
        sessions.pop(request["session"]).close()
    return None


def main():
    for line in sys.stdin.buffer:
        if not line.strip():
            continue
        request = json.loads(line)
        try:
            reply = {"result": answer(request)}
        except Problem as problem:
            reply = {"error": {"code": problem.code, "message": str(problem)}}
        except Exception as error:
            reply = {"error": {"code": "internal", "message": f"{type(error).__name__}: {error}"}}
        print(json.dumps({"id": request.get("id"), **reply}), flush=True)
    for page in sessions.values():
        page.close()


main()
