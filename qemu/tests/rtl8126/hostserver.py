#!/usr/bin/env python3
"""Host side of the rtl8126 tests: GET /blob (random data made at start), GET /blob.sha256, POST /upload (answers
with the sha256 of what arrived). usage: hostserver.py PORT MB [BIND]"""
import hashlib, http.server, os, sys

PORT, MB = int(sys.argv[1]), int(sys.argv[2])
BIND = sys.argv[3] if len(sys.argv) > 3 else "127.0.0.1"
BLOB = os.urandom(MB * 1024 * 1024)
SUM = hashlib.sha256(BLOB).hexdigest()

class H(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.0"
    def _send(self, body, ctype="application/octet-stream"):
        self.send_response(200)
        self.send_header("Content-Type", ctype)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)
    def do_GET(self):
        if self.path == "/blob":
            self._send(BLOB)
        elif self.path == "/blob.sha256":
            self._send(SUM.encode(), "text/plain")
        else:
            self.send_error(404)
    def do_POST(self):
        n = int(self.headers.get("Content-Length", "0"))
        h, left = hashlib.sha256(), n
        while left:
            b = self.rfile.read(min(left, 1 << 20))
            if not b:
                break
            h.update(b); left -= len(b)
        print(f"upload {n - left} bytes sha256 {h.hexdigest()}", flush=True)
        self._send(h.hexdigest().encode(), "text/plain")

print(f"serving {MB} MiB sha256 {SUM} on {BIND}:{PORT}", flush=True)
http.server.ThreadingHTTPServer((BIND, PORT), H).serve_forever()
