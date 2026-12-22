#!/usr/bin/env python3
"""lmp update 시험용 가짜 GitHub Releases 서버 (UPD-1~5). 바깥 네트워크에 나가지 않는다.

    tests/fake_releases.py <폴더>

- 127.0.0.1의 빈 포트에 뜨고 그 번호를 <폴더>/port에 쓴다.
- 경로마다 할 일은 <폴더>/routes.json (요청마다 다시 읽으므로 시험 도중 바꿔도 된다):
    {"/latest": {"status": 200, "file": "latest.json"},
     "/kost0806/let-me-prompt/releases/download/v9.9.9/lmp-x86_64-linux": {"status": 302, "location": "https://evil.example/x"}}
  "file"은 <폴더> 안 파일 이름, "delay"는 응답 전에 기다릴 초 (시간 초과 시험). 없는 경로는 404.
  "stream_mb": N  → Content-Length 없이 N MiB를 보내고 연결을 닫는다 (크기 한도 시험). 보낸 바이트 수를
                    <폴더>/sent.log에 계속 덮어쓴다 (받는 쪽이 끊으면 거기서 멈춤). 임시 파일에 쓴 뒤
                    이름을 바꾸므로 읽는 쪽은 빈 파일을 보지 않는다.
  "truncate": N   → "file"의 Content-Length를 그대로 알리고 앞 N바이트만 보낸 뒤 닫는다 (잘린 응답 시험).
- 받은 요청은 <폴더>/requests.log에 한 줄씩: `GET /latest ua=lmp/0.1.0 accept=application/vnd.github+json`.
"""
import json
import os
import sys
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

DIR = sys.argv[1]


class Handler(BaseHTTPRequestHandler):
    def do_GET(self):  # noqa: N802 (http.server 규칙)
        with open(os.path.join(DIR, "requests.log"), "a", encoding="utf-8") as f:
            f.write(
                f"GET {self.path} ua={self.headers.get('User-Agent', '')} "
                f"accept={self.headers.get('Accept', '')}\n"
            )
        try:
            with open(os.path.join(DIR, "routes.json"), encoding="utf-8") as f:
                routes = json.load(f)
        except (OSError, ValueError):
            routes = {}
        r = routes.get(self.path.split("?")[0])
        if r is None:
            self.send_response(404)
            body = b'{"message":"Not Found"}'
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)
            return
        time.sleep(r.get("delay", 0))
        if "stream_mb" in r:
            self.send_response(r.get("status", 200))
            self.end_headers()
            chunk = b"\0" * (1 << 16)
            sent = 0
            log = os.path.join(DIR, "sent.log")
            tmp = f"{log}.{threading.get_ident()}.tmp"
            try:
                for _ in range(r["stream_mb"] * 16):
                    self.wfile.write(chunk)
                    sent += len(chunk)
                    # "w"로 바로 열면 쓰는 동안 파일이 비어 있어, 그때 읽은 시험이 빈 값을 받는다.
                    with open(tmp, "w", encoding="utf-8") as f:
                        f.write(str(sent))
                    os.replace(tmp, log)
            except OSError:
                pass
            return
        self.send_response(r.get("status", 200))
        if "location" in r:
            self.send_header("Location", r["location"])
        body = b""
        if "file" in r:
            with open(os.path.join(DIR, r["file"]), "rb") as f:
                body = f.read()
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body[: r.get("truncate", len(body))])

    def log_message(self, *args):
        pass


srv = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
with open(os.path.join(DIR, "port.tmp"), "w", encoding="utf-8") as f:
    f.write(str(srv.server_address[1]))
os.rename(os.path.join(DIR, "port.tmp"), os.path.join(DIR, "port"))
srv.serve_forever()
