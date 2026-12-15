#!/usr/bin/env python3
"""HTTP server for the usb-ax88179 test guest: GET serves files from DIR, POST answers '<md5> <bytes>' of the body.
usage: hostserver.py PORT DIR    (binds 127.0.0.1; the guest reaches it through slirp as 10.0.2.2:PORT)"""
import functools, hashlib, http.server, sys

class Handler(http.server.SimpleHTTPRequestHandler):
    def do_POST(self):
        left = int(self.headers.get("Content-Length", "0"))
        h, n = hashlib.md5(), 0
        while left > 0:
            b = self.rfile.read(min(65536, left))
            if not b:
                break
            h.update(b); n += len(b); left -= len(b)
        body = f"{h.hexdigest()} {n}".encode()
        self.send_response(200)
        self.send_header("Content-Type", "text/plain")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *a):
        pass

port, root = int(sys.argv[1]), sys.argv[2]
http.server.ThreadingHTTPServer(("127.0.0.1", port), functools.partial(Handler, directory=root)).serve_forever()
