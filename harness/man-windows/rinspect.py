"""Minimal rune-inspect v2 JSON-RPC client (newline-delimited, Windows named pipe).

Stdlib only. Connects to the pipe served by a rune app started with
--inspect-socket <name>. One synchronous request/response at a time.
"""
import json, os, time

class InspectError(Exception):
    pass

PIPE_PREFIX = "\\\\.\\pipe\\"

class Inspect:
    def __init__(self, name, connect_timeout=30.0):
        if not name.startswith(PIPE_PREFIX):
            name = PIPE_PREFIX + name
        self.path = name
        deadline = time.time() + connect_timeout
        while True:
            try:
                self.fd = os.open(self.path, os.O_RDWR | os.O_BINARY)
                break
            except OSError as e:
                if time.time() > deadline:
                    raise InspectError("cannot connect to %s: %s" % (self.path, e))
                time.sleep(0.25)
        self.rf = os.fdopen(self.fd, "rb", buffering=0)
        self.wf = os.fdopen(os.dup(self.fd), "wb", buffering=0)
        self.next_id = 1
        self.rbuf = b""
        self.hello = self.call("hello")

    def call(self, method, params=None, timeout=30.0):
        rid = self.next_id
        self.next_id += 1
        req = {"jsonrpc": "2.0", "id": rid, "method": method}
        if params is not None:
            req["params"] = params
        line = json.dumps(req) + "\n"
        self.wf.write(line.encode("utf-8"))
        self.wf.flush()
        deadline = time.time() + timeout
        while time.time() < deadline:
            chunk = os.read(self.fd, 65536)
            if not chunk:
                raise InspectError("pipe closed")
            self.rbuf += chunk
            while b"\n" in self.rbuf:
                raw, self.rbuf = self.rbuf.split(b"\n", 1)
                if not raw:
                    continue
                msg = json.loads(raw.decode("utf-8"))
                if msg.get("id") != rid:
                    continue
                if "error" in msg and msg["error"] is not None:
                    raise InspectError("%s: %s" % (method, msg["error"]))
                return msg.get("result")
            if len(self.rbuf) > 32 * 1024 * 1024:
                raise InspectError("response too large")
        raise InspectError("%s: timed out" % method)

    def wait(self, key=None, text=None, idle=False, frame=None, timeout=30.0):
        p = {}
        if key: p["key"] = key
        if text: p["text"] = text
        if idle: p["idle"] = True
        if frame is not None: p["frame"] = frame
        return self.call("wait", p, timeout=timeout + 5)

    def snap(self, path, rect=None):
        p = {"path": path}
        if rect:
            p["rect"] = list(rect)
        return self.call("snap", p)

    def tree(self, **kw):
        return self.call("tree", kw or {})

    def find(self, key, **kw):
        p = {"key": key}
        p.update(kw)
        return self.call("find", p)

    def click(self, key, **kw):
        p = {"key": key}
        p.update(kw)
        return self.call("click", p)

    def input(self, events, **kw):
        p = {"events": events}
        p.update(kw)
        return self.call("input", p)

    def event(self, ev, **kw):
        p = {"event": ev}
        p.update(kw)
        return self.call("input", p)

    def capture(self, path, **kw):
        p = {"path": path}
        p.update(kw)
        return self.call("capture.save", p)

    def windows(self):
        return self.call("windows")

    def quit(self):
        try:
            return self.call("quit")
        except InspectError:
            return None

    def close(self):
        for f in (self.rf, self.wf):
            try:
                f.close()
            except Exception:
                pass
