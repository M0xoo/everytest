"""What the scripts of the flows talk to: says back what it was asked. It also has the pages of the flows for the web."""

import json
import sys
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

PAGES = Path(__file__).resolve().parent / "web" / "pages"


class Echo(BaseHTTPRequestHandler):
    def answer(self):
        path = self.path.partition("?")[0]
        if path.endswith(".html"):
            content = (PAGES / Path(path).name).read_bytes()
            self.send_response(200)
            self.send_header("Content-Type", "text/html")
            self.send_header("Content-Length", str(len(content)))
            self.end_headers()
            self.wfile.write(content)
            return
        size = int(self.headers.get("Content-Length") or 0)
        said = {"method": self.command, "body": self.rfile.read(size).decode(), "header": self.headers.get("X-Own")}
        content = json.dumps(said).encode()
        self.send_response(200 if self.path == "/echo" else 404)
        self.send_header("Content-Length", str(len(content)))
        self.end_headers()
        self.wfile.write(content)

    do_GET = do_POST = answer

    def log_message(self, *_):
        pass


if __name__ == "__main__":
    ThreadingHTTPServer(("127.0.0.1", int(sys.argv[1])), Echo).serve_forever()
