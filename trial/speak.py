"""Speaks to a plugin as EveryTest does."""
import base64, json, queue, subprocess, threading


class Plugin:
    def __init__(self, program):
        self.process = subprocess.Popen([program], stdin=subprocess.PIPE, stdout=subprocess.PIPE)
        self.next, self.answers, self.events = 0, queue.Queue(), {}
        threading.Thread(target=self.listen, daemon=True).start()
        self.ask("hello", params={"protocol": 1})

    def listen(self):
        for line in self.process.stdout:
            message = json.loads(line)
            if message.get("event"):
                self.events.setdefault(message["session"], queue.Queue()).put(message)
            else:
                self.answers.put(message)

    def ask(self, method, **more):
        self.next += 1
        self.process.stdin.write(json.dumps({"id": self.next, "method": method, **more}).encode() + b"\n")
        self.process.stdin.flush()
        answer = self.answers.get(timeout=600)
        if answer.get("error"):
            raise RuntimeError(answer["error"]["message"])
        return answer.get("result")

    def open(self, **options):
        session = self.ask("open", params={"directory": "/", "options": options})
        self.events.setdefault(session, queue.Queue())
        return session

    def call(self, session, action, params=None):
        return self.ask("call", session=session, action=action, params=params)

    def run(self, session, line, give=None):
        self.call(session, "start", {"command": line})
        if give is not None:
            self.call(session, "write", {"data": base64.b64encode(give).decode()})
        out, said = b"", ""
        while True:
            event = self.events[session].get(timeout=600)
            data = event.get("data") or {}
            if event["event"] == "data":
                out += base64.b64decode(data["data"])
            elif event["event"] == "said":
                said += data["text"] + "\n"
            else:
                return out.decode(), said, data.get("code"), data.get("lost")
