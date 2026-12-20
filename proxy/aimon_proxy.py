#!/usr/bin/env python3
"""Optional AI Monitor proxy: track an app's AI usage by changing only its base URL. Standard library only.

    python3 aimon_proxy.py

Listens on 127.0.0.1:8787. Point an app at  http://127.0.0.1:8787/p/<project>/<provider>  instead of the provider's
address:

    ANTHROPIC_BASE_URL=http://127.0.0.1:8787/p/my-app/anthropic     (the SDK adds /v1/messages)
    OPENAI_BASE_URL=http://127.0.0.1:8787/p/my-app/openai/v1
    Ollama:  http://127.0.0.1:8787/p/my-app/ollama      LM Studio: http://127.0.0.1:8787/p/my-app/lmstudio/v1

Requests are forwarded unchanged, API keys included, and answers are streamed back as they arrive. The token counts
in each answer become one line in AI Monitor's inbox (proxy.jsonl). Keys, headers and bodies are not stored or logged.
OpenAI-style streams only carry usage when the app asks for it (stream_options: {"include_usage": true}).
Add or change providers with  --upstream name=https://host  (repeatable).
"""

from __future__ import annotations

import argparse
import http.client
import json
import threading
import time
import urllib.parse
from collections.abc import Iterator
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from typing import Any

UPSTREAMS = {
    "anthropic": "https://api.anthropic.com",
    "openai": "https://api.openai.com",
    "ollama": "http://127.0.0.1:11434",
    "lmstudio": "http://127.0.0.1:1234",
}
LOCAL = {"ollama", "lmstudio"}
INBOX = Path.home() / "Library/Application Support/aimon/inbox"
HOP = {
    "connection",
    "keep-alive",
    "proxy-authenticate",
    "proxy-authorization",
    "te",
    "trailers",
    "transfer-encoding",
    "upgrade",
    "content-length",
    "host",
    "accept-encoding",
}
MAX_KEPT = 16 * 1024 * 1024
lock = threading.Lock()


def objects(body: bytes) -> Iterator[Any]:
    """JSON objects in a reply: one document, server-sent events, or one object per line."""
    text = body.decode("utf-8", "replace")
    try:
        yield json.loads(text)
        return
    except ValueError:
        pass
    for raw in text.splitlines():
        line = raw.strip()
        if line.startswith("data:"):
            line = line[5:].strip()
        if line.startswith("{"):
            try:
                yield json.loads(line)
            except ValueError:
                pass


def usage_from_obj(o: Any, model: str | None, got: dict[str, int]) -> str | None:
    """Fold one JSON object into running (model, token maxes)."""
    if not isinstance(o, dict):
        return model
    message = o.get("message")
    msg: dict[str, Any] = message if isinstance(message, dict) else {}
    model = o.get("model") or msg.get("model") or model
    u = o.get("usage") or msg.get("usage") or {}
    if not isinstance(u, dict):
        u = {}
    if "prompt_tokens" in u:
        cached = (u.get("prompt_tokens_details") or {}).get("cached_tokens") or 0
        cand = {
            "in": max(0, (u.get("prompt_tokens") or 0) - cached),
            "out": u.get("completion_tokens") or 0,
            "cr": cached,
            "cw": 0,
        }
    elif "eval_count" in o or "prompt_eval_count" in o:
        cand = {"in": o.get("prompt_eval_count") or 0, "out": o.get("eval_count") or 0, "cr": 0, "cw": 0}
    else:
        cc = u.get("cache_creation")
        if isinstance(cc, dict):
            cw = (cc.get("ephemeral_5m_input_tokens") or 0) + (cc.get("ephemeral_1h_input_tokens") or 0)
        else:
            cw = u.get("cache_creation_input_tokens") or 0
        cand = {
            "in": u.get("input_tokens") or 0,
            "out": u.get("output_tokens") or 0,
            "cr": u.get("cache_read_input_tokens") or 0,
            "cw": cw,
        }
    for k in got:
        got[k] = max(got[k], int(cand[k] or 0))
    return model


def usage_of(body: bytes) -> tuple[str | None, int, int, int, int]:
    """(model, in, out, cache_read, cache_write) from a reply; the largest value seen for each field wins."""
    model: str | None = None
    got = {"in": 0, "out": 0, "cr": 0, "cw": 0}
    for o in objects(body):
        model = usage_from_obj(o, model, got)
    return model, got["in"], got["out"], got["cr"], got["cw"]


class StreamUsage:
    """Incrementally extracts usage from SSE/NDJSON streams without buffering large bodies."""

    def __init__(self, streaming: bool) -> None:
        self.streaming = streaming
        self.model: str | None = None
        self.got = {"in": 0, "out": 0, "cr": 0, "cw": 0}
        self.pending = b""
        self.kept: list[bytes] = []
        self.size = 0

    def feed(self, chunk: bytes) -> None:
        if self.streaming:
            data = self.pending + chunk
            lines = data.split(b"\n")
            self.pending = lines.pop()
            for raw in lines:
                self._parse_line(raw)
        elif self.size < MAX_KEPT:
            self.kept.append(chunk)
            self.size += len(chunk)

    def _parse_line(self, raw: bytes) -> None:
        if b"usage" not in raw and b"eval_count" not in raw and b"model" not in raw:
            return
        line = raw.decode("utf-8", "replace").strip()
        if line.startswith("data:"):
            line = line[5:].strip()
        if line.startswith("{"):
            try:
                self.model = usage_from_obj(json.loads(line), self.model, self.got)
            except ValueError:
                pass

    def finish(self) -> tuple[str | None, int, int, int, int]:
        if self.streaming:
            if self.pending:
                self._parse_line(self.pending)
            return self.model, self.got["in"], self.got["out"], self.got["cr"], self.got["cw"]
        return usage_of(b"".join(self.kept))


def record_usage(project: str, provider: str, usage: tuple[str | None, int, int, int, int]) -> None:
    try:
        model, i, o, cr, cw = usage
        if i + o + cr + cw == 0:
            return
        line: dict[str, object] = {
            "ts": int(time.time()),
            "project": project,
            "model": model or "?",
            "in": i,
            "out": o,
            "cache_read": cr,
            "cache_write": cw,
        }
        if provider in LOCAL:
            line["local"] = True
        with lock:
            INBOX.mkdir(parents=True, exist_ok=True)
            with open(INBOX / "proxy.jsonl", "a") as f:
                f.write(json.dumps(line) + "\n")
    except Exception:
        pass


def record(project: str, provider: str, body: bytes) -> None:
    record_usage(project, provider, usage_of(body))


def read_chunked(rfile: Any) -> bytes:
    chunks: list[bytes] = []
    while True:
        line = rfile.readline().strip()
        if not line:
            break
        size = int(line.split(b";", 1)[0], 16)
        if size == 0:
            while rfile.readline().strip():
                pass
            break
        chunks.append(rfile.read(size))
        rfile.read(2)
    return b"".join(chunks)


class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, format: str, *args: Any) -> None:
        pass

    def fail(self, code: int, msg: str) -> None:
        data = json.dumps({"error": msg}).encode()
        self.send_response(code)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.send_header("Connection", "close")
        self.end_headers()
        self.wfile.write(data)
        self.close_connection = True

    def handle_any(self) -> None:
        parts = urllib.parse.urlsplit(self.path)
        seg = parts.path.split("/", 4)
        if len(seg) < 4 or seg[1] != "p" or seg[3] not in UPSTREAMS:
            return self.fail(404, "use /p/<project>/<provider>/..., providers: " + ", ".join(UPSTREAMS))
        project, provider = urllib.parse.unquote(seg[2]), seg[3]
        rest = "/" + (seg[4] if len(seg) > 4 else "")
        up = urllib.parse.urlsplit(UPSTREAMS[provider])
        te = (self.headers.get("Transfer-Encoding") or "").lower()
        body: bytes | None = None
        if "chunked" in te:
            try:
                body = read_chunked(self.rfile)
            except ValueError:
                return self.fail(400, "invalid chunked body")
        else:
            raw_len = self.headers.get("Content-Length")
            if raw_len:
                try:
                    n = int(raw_len)
                except ValueError:
                    return self.fail(400, "invalid Content-Length")
                body = self.rfile.read(n) if n > 0 else None
        headers = {k: v for k, v in self.headers.items() if k.lower() not in HOP}
        headers["Host"] = up.netloc
        headers["Accept-Encoding"] = "identity"
        if body is not None:
            headers["Content-Length"] = str(len(body))
        conn: http.client.HTTPConnection
        try:
            if up.scheme == "https":
                conn = http.client.HTTPSConnection(up.netloc, timeout=600)
            else:
                conn = http.client.HTTPConnection(up.netloc, timeout=600)
            query = ("?" + parts.query) if parts.query else ""
            conn.request(self.command, up.path.rstrip("/") + rest + query, body, headers)
            r = conn.getresponse()
        except Exception:
            return self.fail(502, "could not reach " + provider)
        self.send_response(r.status)
        for k, v in r.getheaders():
            if k.lower() not in HOP:
                self.send_header(k, v)
        self.send_header("Connection", "close")
        self.end_headers()
        ctype = (r.getheader("Content-Type") or "").lower()
        tracker = StreamUsage("text/event-stream" in ctype or "ndjson" in ctype)
        try:
            while True:
                chunk = r.read1(65536)
                if not chunk:
                    break
                self.wfile.write(chunk)
                self.wfile.flush()
                tracker.feed(chunk)
        except Exception:
            pass
        finally:
            conn.close()
            self.close_connection = True
        if 200 <= r.status < 300:
            record_usage(project, provider, tracker.finish())

    do_GET = do_POST = do_PUT = do_DELETE = do_PATCH = do_OPTIONS = do_HEAD = handle_any


def main() -> None:
    ap = argparse.ArgumentParser(description="AI Monitor usage proxy")
    ap.add_argument("--port", type=int, default=8787)
    ap.add_argument("--upstream", action="append", default=[], metavar="NAME=URL")
    a = ap.parse_args()
    for item in a.upstream:
        name, _, url = item.partition("=")
        UPSTREAMS[name] = url.rstrip("/")
    srv = ThreadingHTTPServer(("127.0.0.1", a.port), Handler)
    srv.daemon_threads = True
    print(f"AI Monitor proxy on http://127.0.0.1:{a.port}  (Ctrl-C to stop)", flush=True)
    try:
        srv.serve_forever()
    except KeyboardInterrupt:
        pass


if __name__ == "__main__":
    main()
