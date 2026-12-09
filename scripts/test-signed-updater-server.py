"""Serve exactly one signed installer and its manifest on ephemeral loopback."""
import argparse
import json
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
import shutil

p = argparse.ArgumentParser()
p.add_argument("--root", type=Path, required=True)
p.add_argument("--version", required=True)
args = p.parse_args()
root = args.root.resolve()
payload = root / "payload.exe"
signature = (root / "payload.exe.sig").read_text().strip()
assert payload.is_file() and signature

class Handler(BaseHTTPRequestHandler):
    def do_GET(self):
        if self.path == "/manifest.json":
            body = json.dumps({"version": args.version, "platforms": {"test-target": {
                "url": f"http://127.0.0.1:{self.server.server_port}/payload.exe",
                "signature": signature}}}).encode()
            self.send_response(200)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)
        elif self.path == "/payload.exe":
            self.send_response(200)
            self.send_header("Content-Type", "application/octet-stream")
            self.send_header("Content-Length", str(payload.stat().st_size))
            self.end_headers()
            with payload.open("rb") as f:
                shutil.copyfileobj(f, self.wfile)
        else:
            self.send_error(404)

with ThreadingHTTPServer(("127.0.0.1", 0), Handler) as server:
    (root / "port.txt").write_text(str(server.server_port), encoding="ascii")
    server.serve_forever()
