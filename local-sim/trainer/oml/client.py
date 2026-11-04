"""Check-in client for `opus-lab serve` (docs/TRAINER_PROTOCOL.md). Standard library only."""
from __future__ import annotations

import json
import socket
import urllib.request


class Client:
    def __init__(self, server: str | None, name: str = "oml-trainer", version: str = "0.1"):
        self.server = server.rstrip("/") if server else None
        self.ident = {"name": name, "version": version, "host": socket.gethostname()}
        self.connected = False

    def call(self, path: str, body=None, timeout: float = 10.0):
        if not self.server:
            return None
        req = urllib.request.Request(self.server + path, data=None if body is None else json.dumps(body).encode(),
                                     headers={"Content-Type": "application/json"}, method="GET" if body is None else "POST")
        with urllib.request.urlopen(req, timeout=timeout) as r:
            return json.loads(r.read() or b"null")

    def report(self, rep: dict):
        """Send a check-in; returns the desired state (or None when offline / unreachable)."""
        if not self.server:
            return None
        try:
            ans = self.call("/api/train/report", {"trainer": self.ident, **rep})
            self.connected = True
            return ans
        except Exception as e:  # server restarting: keep training, try again next time
            if self.connected:
                print(f"[client] server unreachable: {e}")
            self.connected = False
            return None

    def state(self):
        try:
            return self.call("/api/train/state")
        except Exception:
            return None
