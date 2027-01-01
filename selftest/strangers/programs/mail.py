#!/usr/bin/env python3
"""A replacement for EveryTest's `mail` plugin: an SMTP server for tests."""
import base64, binascii, email.utils, html, json, re, socket, sys, threading, time
from email.header import decode_header
from email.message import Message

A = lambda name, kind, text: {"name": name, "kind": kind, "description": text}
ACTIONS = [
    A("to", "select", "The mails to an address, or all of them without one"),
    A("link", "act", "Wait for a mail with a link, and answer where it leads; with a text or a regular expression, one that has this"),
    A("messages", "read", "The mails, in the order in which they came: { from, to, subject, text, html, links, attachments }"),
    A("count", "read", "How many mails there are"),
    A("address", "read", "Where the mail server is, for the app to send to"),
    A("view", "read", "To whom the mails went, and their subjects"),
    A("toHaveCount", "expect", "There are so many mails"),
    A("toBeEmpty", "expect", "There is no mail"),
    A("toHaveMessages", "expect", "The mails have these fields, in this order"),
    A("toContainMessage", "expect", "One of the mails has these fields"),
]
OPTIONS = [{"name": "port", "description": "A port that is always the same, for an app that runs before the test"}]


class Failure(Exception):
    def __init__(self, code, message):
        super().__init__(message)
        self.code = code


def invalid(message):
    return Failure("invalid", message)


# ---------- reading a mail ----------

def split_message(data):
    """Header lines (unfolded, the last of a name wins) and the body."""
    found = re.match(rb"\r?\n", data)
    if found:
        head, body = b"", data[found.end():]
    else:
        found = re.search(rb"\r?\n\r?\n", data)
        head, body = (data[:found.start()], data[found.end():]) if found else (data, b"")
    headers = {}
    for line in re.sub(r"\r?\n(?=[ \t])", "", head.decode("utf-8", "replace")).split("\n"):
        name, colon, value = line.rstrip("\r").partition(":")
        if colon:
            headers[name.strip().lower()] = value.strip()
    return headers, body


def charset_decode(data, charset):
    charset = (charset or "utf-8").lower()
    if charset in ("iso-8859-1", "latin1", "us-ascii", "ascii"):
        charset = "cp1252" if charset in ("iso-8859-1", "latin1") else "utf-8"
    try:
        return data.decode(charset, "replace")
    except LookupError:
        return data.decode("utf-8", "replace")


def words(value):
    """Undo =?charset?b?...?= in a header."""
    value = re.sub(r"(=\?[^?\s]+\?[bBqQ]\?[^?]*\?=)\s+(?==\?)", r"\1", value)

    def one(match):
        try:
            data, charset = decode_header(match.group(0))[0]
            return charset_decode(data, charset) if isinstance(data, bytes) else data
        except Exception:
            return match.group(0)

    return re.sub(r"=\?[^?\s]+\?[bBqQ]\?[^?]*\?=", one, value).strip()


def transfer_decode(body, encoding):
    encoding = encoding.strip().lower()
    try:
        if encoding == "base64":
            data = re.sub(rb"[^A-Za-z0-9+/]", b"", body)
            data = data[: len(data) - (len(data) % 4 == 1)]
            return base64.b64decode(data + b"=" * (-len(data) % 4))
        if encoding == "quoted-printable":
            return binascii.a2b_qp(body)
    except binascii.Error:
        pass
    return body


def multipart(body, boundary):
    marker = re.compile(rb"(?:^|\r?\n)--" + re.escape(boundary.encode("utf-8", "replace")) + rb"(--)?[ \t]*(?=\r?\n|$)")
    start = None
    for found in marker.finditer(body):
        if start is not None:
            yield body[start:found.start()]
        if found.group(1):
            return
        newline = re.compile(rb"\r?\n").match(body, found.end())
        start = newline.end() if newline else found.end()
    if start is not None:
        yield body[start:]


def walk(data, out, depth=0, first=True, related=False):
    headers, body = split_message(data)
    part = Message()
    for name in ("content-type", "content-disposition"):
        if name in headers:
            part[name] = headers[name]
    kind = part.get_content_type()
    boundary = part.get_boundary()
    if kind.startswith("multipart/") and boundary and depth < 20:
        for index, piece in enumerate(multipart(body, boundary)):
            walk(piece, out, depth + 1, index == 0, kind == "multipart/related")
        return
    content = transfer_decode(body, headers.get("content-transfer-encoding", ""))
    attached = part.get_content_disposition() == "attachment"
    if not attached and kind in ("text/plain", "text/html") and (first or not (related or part.get_param("name") is not None)):
        out[kind].append(charset_decode(content, part.get_param("charset")))
    elif not attached and kind.split("/")[0] in ("image", "audio", "video") and (first or not related):
        pass  # shown inside the mail, not a file attached to it
    else:
        name = part.get_filename()
        out["attachments"].append({"name": words(name) if name else None, "size": len(content)})


BREAKS = set("address article aside blockquote br caption center dd details div dl dt fieldset figcaption figure "
             "footer form h1 h2 h3 h4 h5 h6 header hr li main nav ol p pre section summary table tr ul".split())
TOKEN = re.compile(r"""<!--.*?(?:-->|\Z)|<(/?)([A-Za-z][^\s/>]*)(?:"[^"]*"|'[^']*'|[^'">])*>|<[!?/][^>]*>""", re.S)


def html_to_text(source):
    out, space, position = "", False, 0

    def text(chunk):
        nonlocal out, space
        chunk = re.sub(r"[ \t\r\n\f]+", " ", chunk)
        if chunk.startswith(" "):
            space = True
        body = chunk.strip(" ")
        if body:
            if space and out and not out.endswith("\n"):
                out += " "
            out += html.unescape(body)
            space = chunk.endswith(" ")

    while True:
        found = TOKEN.search(source, position)
        text(source[position: found.start() if found else len(source)])
        if not found:
            return out.rstrip()
        position = found.end()
        closing, name = found.group(1), (found.group(2) or "").lower()
        if not closing and name in ("head", "style", "script", "template"):
            end = re.compile("</" + name + r"\b[^>]*>", re.I).search(source, position)
            position = end.end() if end else len(source)
        elif name in ("td", "th"):
            space = True
        elif name in BREAKS:
            if out and (name == "br" or not out.endswith("\n")):
                out += "\n"
            space = False


def read_mail(sender, recipients, data):
    headers, _ = split_message(data)
    parts = {"text/plain": [], "text/html": [], "attachments": []}
    walk(data, parts)
    address = ""
    if "from" in headers:
        try:
            found = email.utils.getaddresses([headers["from"]], strict=False)
        except TypeError:
            found = email.utils.getaddresses([headers["from"]])
        address = found[0][1] if found else ""
    page = "".join(parts["text/html"]) if parts["text/html"] else None
    if parts["text/plain"]:
        text = "".join(parts["text/plain"]).rstrip()
    else:
        text = html_to_text(page) if page is not None else ""
    if page is not None:
        hrefs = re.finditer(r"""<a\s[^>]*?href\s*=\s*(?:"([^"]*)"|'([^']*)')""", page, re.I)
        links = [html.unescape(h.group(1) if h.group(1) is not None else h.group(2)).strip() for h in hrefs]
        links = [link for link in links if "://" in link]
    else:
        links = [link.rstrip(".,:;!?)]'") for link in re.findall(r"""(?i)(?<![A-Za-z0-9_])https?://[^\s<>"]+""", text)]
    mail = {"from": address or sender, "to": ", ".join(recipients), "subject": words(headers.get("subject", "")),
            "text": text, "links": links, "attachments": parts["attachments"]}
    if page is not None:
        mail["html"] = page
    return recipients, mail


# ---------- the SMTP server ----------

changed = threading.Condition()


class Server:
    def __init__(self, port):
        self.mails = []  # (recipients, mail)
        self.socket = socket.socket()
        self.socket.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        try:
            self.socket.bind(("127.0.0.1", port))
            self.socket.listen(64)
        except OSError as error:
            self.socket.close()
            raise invalid(f"cannot listen at port {port}: {error.strerror} (os error {error.errno})")
        self.port = self.socket.getsockname()[1]
        threading.Thread(target=self.accept, daemon=True).start()

    def accept(self):
        while True:
            try:
                client, _ = self.socket.accept()
            except OSError:
                return
            threading.Thread(target=self.talk, args=(client,), daemon=True).start()

    def stop(self):
        try:
            self.socket.shutdown(socket.SHUT_RDWR)
        except OSError:
            pass
        self.socket.close()

    def talk(self, client):
        try:
            with client, client.makefile("rb") as lines:
                self.converse(client, lines)
        except OSError:
            pass

    def converse(self, client, lines):
        def say(*replies):
            client.sendall("".join(r + "\r\n" for r in replies).encode())

        sender, recipients = None, []
        say("220 everytest ESMTP")
        for line in iter(lines.readline, b""):
            command = line.decode("utf-8", "replace").strip()
            verb = command.split(" ", 1)[0].upper()
            path = re.search(r"<([^>]*)>", command)
            address = path.group(1) if path else command.partition(":")[2].strip().split(" ")[0]
            if verb == "EHLO":
                say("250-everytest", "250-PIPELINING", "250-8BITMIME", "250-SMTPUTF8", "250 AUTH PLAIN LOGIN")
            elif verb in ("HELO", "NOOP"):
                say("250 OK")
            elif verb == "RSET":
                sender, recipients = None, []
                say("250 OK")
            elif verb == "AUTH":
                words_ = command.split()
                mechanism = words_[1].upper() if len(words_) > 1 else ""
                prompts = ["334"] if len(words_) < 3 else []
                if mechanism == "LOGIN":
                    prompts = ["334 VXNlcm5hbWU6", "334 UGFzc3dvcmQ6"][len(words_) - 2:]
                for prompt in prompts:
                    say(prompt)
                    lines.readline()
                say("235 OK")
            elif command.upper().startswith("MAIL FROM:"):
                sender, recipients = address, []
                say("250 OK")
            elif command.upper().startswith("RCPT TO:"):
                if sender is None:
                    say("503 Not yet")
                    continue
                recipients.append(address)
                say("250 OK")
            elif verb == "DATA":
                if not recipients:
                    say("503 Not yet")
                    continue
                say("354 Go on")
                data = []
                for row in iter(lines.readline, b""):
                    if row in (b".\r\n", b".\n"):
                        break
                    data.append(row[1:] if row.startswith(b".") else row)
                else:
                    return  # cut off: no mail
                try:
                    mail = read_mail(sender, recipients, b"".join(data))
                except Exception as error:
                    print(f"our-mail: cannot read a mail: {error!r}", file=sys.stderr)
                    say("554 Cannot read this mail")
                    continue
                with changed:
                    self.mails.append(mail)
                    changed.notify_all()
                sender, recipients = None, []
                say("250 OK")
            elif verb == "QUIT":
                say("221 Bye")
                return
            else:
                say("502 Unknown")


# ---------- what tests see ----------

sessions = {}  # number -> {"server", "start", "shared"}
shared = {}  # port -> Server


def open_session(number, options):
    port = (options or {}).get("port")
    if port is not None and (type(port) is not int or not 0 <= port <= 65535):
        raise invalid(f"invalid parameters: port has to be a number from 0 to 65535, not {json.dumps(port)}")
    with changed:
        if port:
            server = shared.get(port) or shared.setdefault(port, Server(port))
        else:
            server = Server(0)
        sessions[number] = {"server": server, "start": len(server.mails), "shared": bool(port)}
    return number


def close_session(number):
    with changed:
        session = sessions.pop(number, None)
        changed.notify_all()
    if session and not session["shared"]:
        session["server"].stop()


def compact(value):
    return json.dumps(value, ensure_ascii=False, separators=(",", ":"))


def short(text):
    return text[:300] + "…" if len(text) > 300 else text


def received(mails):
    if not mails:
        return "Received: no messages"
    lines = [f'\n  {m["to"]}: ' + compact({"from": m["from"], "subject": m["subject"], "text": short(m["text"])}) for _, m in mails[:10]]
    if len(mails) > 10:
        lines.append(f"\n  … and {len(mails) - 10} more")
    return "Received: " + "".join(lines)


def regex(value):
    """A JavaScript regular expression, as far as Python can say the same."""
    source, flags = value["regex"], value.get("flags", "")
    classes = {"d": "0-9", "w": "A-Za-z0-9_",
               "s": "\\t\\n\\x0b\\x0c\\r \\xa0\\u1680\\u2000-\\u200a\\u2028\\u2029\\u202f\\u205f\\u3000\\ufeff"}
    ENDS = "\\n\\r\\u2028\\u2029"  # what JavaScript takes for the end of a line
    out, inside, i = [], False, 0
    while i < len(source):
        char = source[i]
        if char == "\\" and i + 1 < len(source):
            next_ = source[i + 1]
            named = re.match(r"k<(\w+)>", source[i + 1:])
            letters = re.match(r"p\{(?:L|Letter)\}", source[i + 1:])
            if next_.lower() in classes:
                body = classes[next_.lower()]
                if inside:
                    out.append(body if next_.islower() else "\\" + next_)
                else:
                    out.append(f"[{'' if next_.islower() else '^'}{body}]")
            elif next_ == "b" and not inside:
                w = "[A-Za-z0-9_]"
                out.append(f"(?:(?<={w})(?!{w})|(?<!{w})(?={w}))")
            elif named:
                out.append(f"(?P={named.group(1)})")
                i += len(named.group(0)) + 1
                continue
            elif letters and not inside:
                out.append(r"[^\W\d_]")
                i += len(letters.group(0)) + 1
                continue
            elif next_ == "/":
                out.append("/")
            else:
                out.append(char + next_)
            i += 2
            continue
        if inside:
            inside = char != "]"
            out.append("\\[" if char == "[" else char)
        elif char == "[":
            inside = True
            out.append(char)
        elif char == "$":
            out.append(rf"(?=[{ENDS}]|\Z)" if "m" in flags else r"\Z")
        elif char == "^" and "m" in flags:
            out.append(rf"(?<![^{ENDS}])")
        elif char == "." and "s" not in flags:
            out.append(f"[^{ENDS}]")
        elif re.match(r"\(\?<(?![=!])", source[i:]):
            out.append("(?P<")
            i += 3
            continue
        else:
            out.append(char)
        i += 1
    bits = sum(bit for letter, bit in (("i", re.I), ("s", re.S)) if letter in flags)
    try:
        pattern = re.compile("".join(out), bits)
    except re.error as error:
        raise invalid(f"our-mail cannot read the regular expression /{source}/: {error}")
    return pattern.search


def is_regex(value):
    return isinstance(value, dict) and isinstance(value.get("regex"), str) and set(value) <= {"regex", "flags"}


def matches(mail, wanted):
    if not isinstance(wanted, dict):
        return False
    for key, value in wanted.items():
        if key not in mail:
            return False
        if is_regex(value):
            if not (isinstance(mail[key], str) and regex(value)(mail[key])):
                return False
        elif mail[key] != value:
            return False
    return True


def wait_for(number, timeout, look):
    """Call look(mails) until it answers something else than None, or the time is over."""
    end = None if timeout is None else time.monotonic() + timeout / 1000
    with changed:
        while True:
            session = sessions.get(number)
            if not session:
                raise Failure("closed", "the session is gone")
            mails = session["server"].mails[session["start"]:]
            found = look(mails)
            if found is not None:
                return found
            left = None if end is None else end - time.monotonic()
            if left is not None and left <= 0:
                return None
            changed.wait(left)


def call(number, action, params):
    args = params.get("args") or []
    if action not in {a["name"] for a in ACTIONS} - {"to"}:
        raise Failure("unsupported", f"mail has no {action}")
    with changed:
        session = sessions.get(number)
        if not session:
            raise Failure("closed", "the session is gone")
        everything = session["server"].mails[session["start"]:]
    if action == "address":
        return f"smtp://127.0.0.1:{session['server'].port}"
    if action == "view":
        return {"title": "Mails", "lines": [f'mail to {m["to"]}: {compact(m["subject"])}' for _, m in everything]}

    target = params.get("target") or []
    if len(target) != 1 or target[0]["name"] != "to":
        raise invalid("choose mails with to() first")
    chosen = target[0].get("args") or []
    if chosen and not isinstance(chosen[0], str):
        raise invalid("to() needs an address")

    def select(mails):
        if not chosen:
            return mails
        return [m for m in mails if chosen[0].lower() in (r.lower() for r in m[0])]

    if action == "messages":
        return [m for _, m in select(everything)]
    if action == "count":
        return len(select(everything))

    timeout, negated = params.get("timeout"), bool(params.get("not"))
    first = args[0] if args else None
    if action == "link":
        if is_regex(first):
            wanted = regex(first)
        elif isinstance(first, str):
            wanted = lambda link: first in link
        else:
            wanted = lambda link: True
        look = lambda mails: next((l for _, m in reversed(select(mails)) for l in m["links"] if wanted(l)), None)
        link = wait_for(number, timeout, look)
        if link is None:
            raise Failure("timeout", "there is no such link\n" + received(select(snapshot(number))))
        return link

    if action == "toHaveCount":
        if type(first) not in (int, float) or first < 0 or first != int(first):
            raise invalid("toHaveCount() needs a number")
        met, expected = lambda m: len(m) == first, f"{int(first)} messages"
    elif action == "toBeEmpty":
        met, expected = lambda m: not m, "no messages"
    elif action == "toContainMessage":
        met = lambda m: any(matches(x, first) for _, x in m)
        expected = "a message like " + compact(first)
    else:
        if not isinstance(first, list):
            raise invalid("toHaveMessages() needs a list of messages")
        met = lambda m: len(m) == len(first) and all(matches(x, w) for (_, x), w in zip(m, first))
        expected = "".join("\n  " + compact(w) for w in first)
    if wait_for(number, timeout, lambda mails: True if met(select(mails)) != negated else None) is None:
        raise Failure("timeout", f"Expected: {'not ' if negated else ''}{expected}\n{received(select(snapshot(number)))}")
    return None


def snapshot(number):
    with changed:
        session = sessions.get(number)
        return session["server"].mails[session["start"]:] if session else []


# ---------- the protocol ----------

printing = threading.Lock()


def answer(request):
    method, params = request.get("method"), request.get("params") or {}
    if method == "hello":
        return {"name": "mail", "version": "1.0.0", "protocol": 1, "options": OPTIONS, "actions": ACTIONS}
    if method == "open":
        return open_session(request["id"], params.get("options"))
    if method == "call":
        return call(request.get("session"), request.get("action"), params)
    if method == "close":
        close_session(request.get("session"))
    return None


def serve(request):
    try:
        reply = {"result": answer(request)}
    except Failure as error:
        reply = {"error": {"code": error.code, "message": str(error)}}
    except Exception as error:
        reply = {"error": {"code": "internal", "message": " ".join(f"our-mail: {error!r}".split())}}
    line = json.dumps({"id": request.get("id"), **reply})
    with printing:
        print(line, flush=True)


def main():
    running = []
    for line in sys.stdin:
        if not line.strip():
            continue
        request = json.loads(line)
        if request.get("method") == "shutdown":
            serve(request)
            break
        if request.get("method") == "call":
            thread = threading.Thread(target=serve, args=(request,), daemon=True)
            thread.start()
            running = [t for t in running if t.is_alive()] + [thread]
        else:
            serve(request)
    # Nobody sends more mails to a program that is ending: let what waits give up.
    for number in list(sessions):
        close_session(number)
    for thread in running:
        thread.join(5)


if __name__ == "__main__":
    main()
