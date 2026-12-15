#!/usr/bin/env python3
"""Host side of the i219 Linux test: GET /blob serves a fixed random file, POST /upload answers the sha256 of the body.
usage: server.py DIR [PORT]   (binds 127.0.0.1, which the guest reaches as 10.0.2.2 through slirp)"""
import hashlib, http.server, os, sys
d = sys.argv[1]; port = int(sys.argv[2]) if len(sys.argv) > 2 else 18219
blob = os.path.join(d, 'blob')
if not os.path.exists(blob):
    with open(blob, 'wb') as f:
        f.write(os.urandom(32 << 20))
class H(http.server.BaseHTTPRequestHandler):
    protocol_version = 'HTTP/1.0'
    def do_GET(self):
        if self.path != '/blob':
            self.send_error(404); return
        data = open(blob, 'rb').read()
        self.send_response(200); self.send_header('Content-Length', str(len(data))); self.end_headers()
        self.wfile.write(data)
    def do_POST(self):
        n = int(self.headers.get('Content-Length', 0)); h = hashlib.sha256(); left = n
        while left:
            c = self.rfile.read(min(left, 1 << 16))
            if not c: break
            h.update(c); left -= len(c)
        out = h.hexdigest().encode()
        sys.stderr.write('upload %d bytes sha256 %s\n' % (n - left, out.decode()))
        self.send_response(200); self.send_header('Content-Length', str(len(out))); self.end_headers()
        self.wfile.write(out)
http.server.ThreadingHTTPServer(('127.0.0.1', port), H).serve_forever()
