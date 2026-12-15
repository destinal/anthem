#!/usr/bin/env python3
"""Host side of the RTL8153 test (copied from the igc agent): serves a random blob (GET /blob, /blob.sha256) and
hashes uploads (POST /upload answers with the sha256 of the body).
usage: hostsrv.py PORT BLOB   (binds 127.0.0.1, which slirp guests reach as 10.0.2.2)"""
import hashlib, http.server, sys

PORT, BLOB = int(sys.argv[1]), sys.argv[2]
DATA = open(BLOB, "rb").read()
SHA = hashlib.sha256(DATA).hexdigest().encode()

class H(http.server.BaseHTTPRequestHandler):
    def _send(self, body):
        self.send_response(200)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)
    def do_GET(self):
        if self.path == "/blob":
            self._send(DATA)
        elif self.path == "/blob.sha256":
            self._send(SHA)
        else:
            self.send_error(404)
    def do_POST(self):
        n = int(self.headers.get("Content-Length", 0))
        h = hashlib.sha256()
        while n > 0:
            chunk = self.rfile.read(min(n, 1 << 20))
            if not chunk:
                break
            h.update(chunk)
            n -= len(chunk)
        self._send(h.hexdigest().encode())

http.server.ThreadingHTTPServer(("127.0.0.1", PORT), H).serve_forever()
