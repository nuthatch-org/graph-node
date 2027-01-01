"""Self-test for the keyless RPC proxy embedded in scripts/quickstart.sh.

Runs the proxy as quickstart starts it, against fake upstream endpoints.
Run with: python3 -I scripts/test_quickstart.py
"""
import json
import re
import socket
import subprocess
import sys
import tempfile
import threading
import unittest
import urllib.error
import urllib.request
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

SCRIPT = Path(__file__).resolve().parent / "quickstart.sh"


def proxy_source():
    m = re.search(r'^RPC_PROXY_SERVER = r"""\n(.*?)^"""$', SCRIPT.read_text(), re.S | re.M)
    if not m:
        raise RuntimeError("RPC_PROXY_SERVER not found in quickstart.sh")
    return m.group(1)


def free_port():
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


class Upstream:
    """A fake JSON-RPC endpoint. `policy(batch)` returns (status, body) for one HTTP request."""

    def __init__(self, policy):
        self.batches = []
        self.policy = policy
        outer = self

        class H(BaseHTTPRequestHandler):
            def log_message(self, *args):
                pass

            def do_POST(self):
                batch = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
                outer.batches.append(len(batch))
                status, body = outer.policy(batch)
                data = json.dumps(body).encode()
                self.send_response(status)
                self.send_header("Content-Type", "application/json")
                self.send_header("Content-Length", str(len(data)))
                self.end_headers()
                self.wfile.write(data)

        self.server = ThreadingHTTPServer(("127.0.0.1", free_port()), H)
        self.url = f"http://127.0.0.1:{self.server.server_address[1]}"
        threading.Thread(target=self.server.serve_forever, daemon=True).start()

    def close(self):
        self.server.shutdown()
        self.server.server_close()


def healthy(batch):
    out = []
    for r in batch:
        result = "0x1" if r["method"] == "eth_chainId" else []
        out.append({"jsonrpc": "2.0", "id": r["id"], "result": result})
    return 200, out


def rate_limited(batch):
    return 429, {"jsonrpc": "2.0", "id": None, "error": {"code": -32005, "message": "rate limit exceeded"}}


def archive_refused(batch):
    out = []
    for r in batch:
        if r["method"] == "eth_getLogs":
            out.append({"jsonrpc": "2.0", "id": r["id"], "error": {
                "code": -32602, "message": "Archive requests require a personal token."}})
        else:
            out.append({"jsonrpc": "2.0", "id": r["id"], "result": "0x1"})
    return 200, out


class RpcProxyTest(unittest.TestCase):
    def start(self, *endpoints):
        port = free_port()
        src = Path(tempfile.mkdtemp()) / "rpc-proxy.py"
        src.write_text(proxy_source())
        proc = subprocess.Popen([sys.executable, "-I", str(src), str(port), json.dumps([u.url for u in endpoints])])
        self.addCleanup(lambda: (proc.kill(), proc.wait()))
        url = f"http://127.0.0.1:{port}"
        for _ in range(100):
            try:
                self.post(url, [{"jsonrpc": "2.0", "id": 0, "method": "eth_chainId", "params": []}])
                return url
            except OSError:
                threading.Event().wait(0.05)
        self.fail("proxy did not start")

    @staticmethod
    def post(url, body):
        req = urllib.request.Request(url, json.dumps(body).encode(), {"Content-Type": "application/json"})
        with urllib.request.build_opener(urllib.request.ProxyHandler({})).open(req, timeout=30) as r:
            return json.load(r)

    def test_batch_is_split_into_groups_of_three_and_keeps_order(self):
        up = Upstream(healthy)
        self.addCleanup(up.close)
        url = self.start(up)
        batch = [{"jsonrpc": "2.0", "id": i, "method": "eth_chainId", "params": []} for i in range(7)]
        out = self.post(url, batch)
        self.assertEqual(up.batches[1:], [3, 3, 1])
        self.assertEqual([r["id"] for r in out], list(range(7)))
        self.assertTrue(all(r["result"] == "0x1" for r in out))

    def test_rate_limit_falls_back_to_next_endpoint(self):
        first, second = Upstream(rate_limited), Upstream(healthy)
        self.addCleanup(first.close)
        self.addCleanup(second.close)
        url = self.start(first, second)
        out = self.post(url, {"jsonrpc": "2.0", "id": 5, "method": "eth_chainId", "params": []})
        self.assertEqual(out, {"jsonrpc": "2.0", "id": 5, "result": "0x1"})

    def test_archive_refusal_inside_http_200_falls_back(self):
        first, second = Upstream(archive_refused), Upstream(healthy)
        self.addCleanup(first.close)
        self.addCleanup(second.close)
        url = self.start(first, second)
        out = self.post(url, {"jsonrpc": "2.0", "id": 9, "method": "eth_getLogs", "params": []})
        self.assertEqual(out["result"], [])

    def test_all_endpoints_failing_returns_an_error_per_request(self):
        first, second = Upstream(rate_limited), Upstream(rate_limited)
        self.addCleanup(first.close)
        self.addCleanup(second.close)
        url = self.start(first, second)
        out = self.post(url, [{"jsonrpc": "2.0", "id": 1, "method": "eth_chainId", "params": []}])
        self.assertEqual(out[0]["id"], 1)
        self.assertEqual(out[0]["error"]["code"], -32000)
        self.assertIn("all RPC endpoints failed", out[0]["error"]["message"])

    def test_malformed_body_is_rejected(self):
        up = Upstream(healthy)
        self.addCleanup(up.close)
        url = self.start(up)
        req = urllib.request.Request(url, b"not json", {"Content-Type": "application/json"})
        with self.assertRaises(urllib.error.HTTPError) as err:
            urllib.request.build_opener(urllib.request.ProxyHandler({})).open(req, timeout=10)
        self.assertEqual(err.exception.code, 400)


if __name__ == "__main__":
    unittest.main()
