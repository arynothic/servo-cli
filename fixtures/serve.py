#!/usr/bin/env python3
"""Serve this directory on localhost; csp.html gets a header blocking all scripts."""
import functools, http.server, pathlib, sys

class Handler(http.server.SimpleHTTPRequestHandler):
    def end_headers(self):
        if self.path.startswith("/csp.html"):
            self.send_header("Content-Security-Policy", "default-src 'none'; script-src 'none'")
        self.send_header("Cache-Control", "max-age=600")
        super().end_headers()
    def log_message(self, *args):
        pass

port = int(sys.argv[1]) if len(sys.argv) > 1 else 8931
root = str(pathlib.Path(__file__).parent)
http.server.ThreadingHTTPServer(("127.0.0.1", port), functools.partial(Handler, directory=root)).serve_forever()
