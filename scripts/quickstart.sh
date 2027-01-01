#!/usr/bin/env bash
# Self-host a subgraph in a disposable Linux x86_64 environment.
# RPC_URL, if set, is the Ethereum mainnet archive endpoint and is used as is.
# Without it, a local keyless proxy on 127.0.0.1 falls back across public endpoints.
set -euo pipefail
: <<'QUICKSTART_PAYLOAD'
eNrtfWtz6siS4F9x9KedOL1jIcA2EzEfSm9hJCyBBCj6C0ggsMTD5iFgYv77ZmaVeNg+3X3uNTMxu9v3+qCqLOU7s7JKgvqP3yaz
fLz+7d/u/uM3b+7Vvf0ka/n79628aU47clyfdJadZ+15UZVZqG8SY1Vs3xb9V68Bt/yWWHkRdRQrnhvyoO9P45nCol5dGvb9+rOZ
b0b9UBr0muuou0yjubGO5WBlW+tnW1VWkbZMO4E3VWcsHVWTbdS3H2y9WU/M8Gh7y9Q2/VVcVdaDft4e9Cp5e6Z0E6u5Gs1jumfY
q0wjOQzjefFgG64Uz/NtdNCfJ97y33/7/Q6kiTZVWR6/V9cwuDp/e086y2S18lrrlbV9O2wKTxnsdHcjN5MnC6WJTEMahO4u6Tdf
o77zgFRaHeV92KtnQD1PzGkez8PKqNN4Hcl1oGi8Jgw4VUGCnlHEJnBwXD5jG/9A8lV80Ya/jW1Gq5EZEO6Lfvh7erDVxio2o2Or
YmwGvdUwNI1sKNe7sZkcvUrSGb/mc/8YzXp6ZEeW0usZihtWlVq7n7vDvvLgVCKpG+rPV3jN+nTUC0CzyWHQj1aJlZ356yurcB4e
YjnfjV6XqaPWitbr4AQXllyVuij7W5cWT5eiH/QzD7eJPp2O5v466jeP7RMM/6Q06kf5aOEBL/U8kYifaWIah2crXEH/we0O1oOe
n4GOj/FhfxTWXsdV/wA2WDx7yyudDU1jG5n7PAbey+vuPKz61eY0mYMt+/YH3YcyygS2DGPTB9phdjF2mfTybaLZFXe2n0amf4j6
7rFllZ514md1bTtlOQD/GJnhAfCW11/hP+t1nmNEXPK2a8/YDmw4jw8Nf9Tzh5G5Cbu5sfFe04PTDeRBr+G0rfy9k+cL11pNw6BZ
G3TBT6vRoTMPX0fB8hD3DPnEm7kBXkHXZigNgbeoH25aMpc/Lk42A33XF0nPWGCEJrJxBN+exlU3H0HUjvvuK8henHx8bmxwHJcp
l8Ze2R9Kidw4DI9LjAOgC/YV98RyoxLP3fzsC8p0MM++9sfS9oCneVRqThbIrhZILvi9cwwkL7Ml/zV8bZt64Qb2cfDqFF43O7S7
juz03Ll7THLvEF/6b+bN97uBvH6wtcHePWb7dvccH+BX03jhqyOz8Yq8u6961e3adddbZVEpu8lj48KOYL/GwdbPelUXzTw2G0eI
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
f/vP/wP9pegf
QUICKSTART_PAYLOAD
exec python3 - "$0" "$@" <<'PY'
import base64, hashlib, json, os, secrets, shutil, signal, socket, subprocess as sp
import sys, time, urllib.error, urllib.parse, urllib.request
from pathlib import Path

script = Path(sys.argv[1]).resolve()
action = sys.argv[2] if len(sys.argv) > 2 else "start"
root = Path.cwd()
state = root / ".quickstart"

VERSION = "v0.45.0-bloodrust.3"
ASSET = "graph-node-generic"
RELEASE = "https://github.com/nuthatch-org/graph-node/releases/download/" + VERSION + "/"
SHA = "b0edae5569a5537625a5300c90b4ce984ff03b68d1c9fa730e27ab6e41829b92"
CID = "QmZt322er3sAga3mqrdSodppQLspHuqytwQBYvENt2Jd8H"
# Keyless endpoints, tried in order. Each is limited in a different way, so a failure moves on.
RPC_ENDPOINTS = ["https://eth.drpc.org", "https://ethereum-rpc.publicnode.com",
                 "https://rpc.mevblocker.io", "https://eth.sentio.xyz"]
HISTORIC_BLOCK = 6000000
STOCK_LAYER = "77cd0b1397e208bf87301cf4d3e80890a79913c359a4e71c5bc559530fd1791a"
STOCK_SHA = "218bb0e23ba00e2ec51b8c5161d944da9768d763b65f91fc2901c4ae22581eaa"
STOCK_MANIFEST = "b0436347fb24f9ae45b6d3959cac97bf60b3238ad1633a875c118ff86a07a0d3"
PG = 55441
HTTP, ADMIN, INDEX, METRICS, MANAGER, IPFS = 45400, 45420, 45430, 45440, 45450, 45470
RPC_PROXY = 45460
QUERY = "{ gravatars(first: 10, orderBy: id, orderDirection: asc) { id owner displayName imageUrl } _meta { block { number } deployment hasIndexingErrors } }"
END = 6179190

# Only tune scratch clusters carry an alternate replay window.
if (root / ".tune-scratch").exists():
    PG = 56441
    HTTP, ADMIN, INDEX, METRICS, MANAGER, IPFS = 46400, 46420, 46430, 46440, 46450, 46470
    RPC_PROXY = 46460
window = state / "tune-window.json"
if window.exists():
    replay = json.loads(window.read_text())
    CID, END = replay["deployment"], replay["end"]
    QUERY = "{ _meta { block { number } deployment hasIndexingErrors } }"

def fail(msg):
    print("Error: " + msg, file=sys.stderr)
    raise SystemExit(1)

def digest(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1024 * 1024), b""):
            h.update(chunk)
    return h.hexdigest()

def run(cmd, **kw):
    return sp.run([str(c) for c in cmd], check=True, stdin=sp.DEVNULL, **kw)

def download(url, dest, expected, headers=()):
    cmd = ["curl", "-fsSL", "--retry", "2", "--connect-timeout", "15", "--max-time", "180"]
    if headers:
        cmd += ["-K", "-"]
        inp = "".join('header = "' + h + '"\n' for h in headers)
        r = sp.run(cmd + ["-o", str(dest), url], input=inp, text=True)
        if r.returncode:
            fail("download failed")
    else:
        run(cmd + ["-o", dest, url])
    actual = digest(dest)
    if actual != expected:
        Path(dest).unlink(missing_ok=True)
        fail("SHA256 mismatch for " + Path(dest).name)
    print(Path(dest).name + ": SHA256 OK", flush=True)

def pgbin():
    found = shutil.which("initdb")
    if found:
        return Path(found).parent
    base = Path("/usr/lib/postgresql")
    if base.is_dir():
        versions = sorted((p for p in base.iterdir() if p.name.isdigit()), key=lambda p: int(p.name), reverse=True)
        for p in versions:
            if (p / "bin/initdb").exists():
                return p / "bin"
    fail("PostgreSQL server (initdb, pg_ctl, postgres) was not found. Put its bin directory on PATH.")

def clean_env():
    env = dict(os.environ)
    for k in list(env):
        if k.startswith("PG") or k.startswith("GRAPH_") or k in (
            "POSTGRES_URL", "ETHEREUM_RPC", "ETHEREUM_WS", "ETHEREUM_IPC",
            "IPFS", "SUBGRAPH", "DISABLE_BLOCK_INGESTOR", "ETHEREUM_REORG_THRESHOLD",
            "ETHEREUM_POLLING_INTERVAL"):
            env.pop(k, None)
    env["NO_PROXY"] = env.get("NO_PROXY", "") + ",localhost,127.0.0.1"
    return env

def config():
    if not (state / "config.json").exists():
        fail("no quickstart in this directory; begin with download")
    return json.loads((state / "config.json").read_text())

def save(c):
    p = state / "config.json"
    tmp = state / "config.tmp"
    tmp.write_text(json.dumps(c))
    os.chmod(tmp, 0o600)
    tmp.replace(p)

def identity(pid):
    try:
        s = Path(f"/proc/{pid}/stat").read_text()
        fields = s[s.rfind(")") + 2:].split()
        if fields[0] == "Z":
            return None
        return fields[19]
    except FileNotFoundError:
        return None

def alive(c, name):
    p = c.get(name)
    return bool(p and identity(p["pid"]) == p["start"])

def spawn(c, name, cmd, env):
    with open(state / (name + ".log"), "ab") as log:
        p = sp.Popen([str(x) for x in cmd], env=env, cwd=root, stdin=sp.DEVNULL,
                     stdout=log, stderr=sp.STDOUT, start_new_session=True)
    c[name] = {"pid": p.pid, "start": identity(p.pid)}
    save(c)

def stop_process(c, name):
    if not alive(c, name):
        return
    pid = c[name]["pid"]
    os.kill(pid, signal.SIGTERM)
    for _ in range(150):
        if not alive(c, name):
            return
        time.sleep(.1)
    os.kill(pid, signal.SIGKILL)
    for _ in range(50):
        if not alive(c, name):
            return
        time.sleep(.1)
    fail("could not stop " + name)

opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
def post(port, path, data, timeout=30):
    req = urllib.request.Request(f"http://127.0.0.1:{port}{path}",
                                 json.dumps(data).encode(), {"Content-Type": "application/json"})
    with opener.open(req, timeout=timeout) as r:
        return json.load(r)

def admin(method, params, timeout=60):
    r = post(ADMIN, "/", {"jsonrpc": "2.0", "id": 1, "method": method, "params": params}, timeout)
    if "error" in r:
        fail(method + ": " + json.dumps(r["error"]))
    return r["result"]

def free_ports(ports):
    for p in ports:
        with socket.socket() as s:
            s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
            try:
                s.bind(("127.0.0.1", p))
            except OSError:
                fail(f"port {p} is already in use; no existing service was changed")

def download_step():
    if os.geteuid() == 0:
        fail("run as a non-root user; PostgreSQL does not initialize as root")
    if state.exists():
        fail("this directory already contains .quickstart; use a new empty directory")
    ports = [PG, HTTP, ADMIN, INDEX, METRICS, MANAGER, IPFS]
    if not os.environ.get("RPC_URL"):
        ports.append(RPC_PROXY)
    free_ports(ports)
    if not shutil.which("curl"):
        fail("curl is required")
    state.mkdir(mode=0o700)
    c = {"password": secrets.token_hex(16)}
    save(c)
    download(RELEASE + ASSET, root / "graph-node", SHA)
    os.chmod(root / "graph-node", 0o755)
    run([root / "graph-node", "--version"])

def postgres_step():
    c = config()
    pg = pgbin()
    c["pgbin"] = str(pg)
    save(c)
    free_ports([PG])
    pw = state / "pw"
    pw.write_text(c["password"] + "\n")
    os.chmod(pw, 0o600)
    with open(state / "initdb.log", "w") as log:
        run([pg / "initdb", "-D", state / "pg", "-U", "graph", "-A", "scram-sha-256",
             "--pwfile=" + str(pw), "--locale=C", "-E", "UTF8"], env=clean_env(), stdout=log, stderr=sp.STDOUT)
    pw.unlink()
    # No Unix socket is needed; TCP listens only on loopback.
    opts = f"-h 127.0.0.1 -p {PG} -k '' -c max_connections=200"
    run([pg / "pg_ctl", "-D", state / "pg", "-l", state / "postgres.log",
         "-o", opts, "-w", "start"], env=clean_env(), stdout=sp.DEVNULL)
    psql = shutil.which("psql") or (str(pg / "psql") if (pg / "psql").exists() else None)
    if not psql:
        fail("psql was not found; put the PostgreSQL client on PATH")
    env = clean_env()
    env["PGPASSWORD"] = c["password"]
    run([psql, "-X", "-h", "127.0.0.1", "-p", str(PG), "-U", "graph", "-d", "postgres",
         "-v", "ON_ERROR_STOP=1", "-c", "CREATE DATABASE graph"], env=env, stdout=sp.DEVNULL)
    print(f"Disposable PostgreSQL is ready on 127.0.0.1:{PG}", flush=True)

SERVER = r"""
import base64, json, sys
from http.server import ThreadingHTTPServer, BaseHTTPRequestHandler
from urllib.parse import urlsplit, parse_qs

data = {k: base64.b64decode(v) for k, v in json.load(open(sys.argv[1]))["files"].items()}
class H(BaseHTTPRequestHandler):
    def log_message(self, *args): pass
    def send(self, code, body):
        self.send_response(code)
        self.send_header("Content-Type", "application/octet-stream")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        if self.command != "HEAD":
            self.wfile.write(body)
    def do_POST(self):
        n = int(self.headers.get("Content-Length") or 0)
        if n: self.rfile.read(n)
        u = urlsplit(self.path)
        if u.path == "/api/v0/version":
            return self.send(200, b'{"Version":"quickstart"}')
        if u.path == "/api/v0/cat":
            cid = parse_qs(u.query).get("arg", [""])[0].removeprefix("/ipfs/")
            if cid in data:
                return self.send(200, data[cid])
        self.send(404, b"not found")
    def do_GET(self):
        self.send(404, b"not found")

ThreadingHTTPServer(("127.0.0.1", int(sys.argv[2])), H).serve_forever()
"""

RPC_PROXY_SERVER = r"""
import json, re, sys, urllib.request
from http.server import ThreadingHTTPServer, BaseHTTPRequestHandler

ENDPOINTS = json.loads(sys.argv[2])
BATCH = 3
TIMEOUT = 20
# Some endpoints refuse with HTTP 200 and a JSON-RPC error rather than a status code.
SOFT = re.compile(r"rate limit|archive|personal token|exceeded|too many", re.I)

def soft(r):
    e = r.get("error")
    return bool(e) and (e.get("code") == -32005 or bool(SOFT.search(str(e.get("message", "")))))

def call(url, body):
    req = urllib.request.Request(url, json.dumps(body).encode(),
                                 {"Content-Type": "application/json", "User-Agent": "quickstart/1.0"})
    with urllib.request.urlopen(req, timeout=TIMEOUT) as r:
        resp = json.load(r)
    return resp if isinstance(resp, list) else [resp]

def relay(items):
    out = [None] * len(items)
    pending = list(range(len(items)))
    last = "no endpoint configured"
    for url in ENDPOINTS:
        retry = []
        for i in range(0, len(pending), BATCH):
            group = pending[i:i + BATCH]
            try:
                replies = {json.dumps(r.get("id")): r for r in call(url, [items[j] for j in group]) if isinstance(r, dict)}
            except Exception as e:
                last = url + ": " + str(e)
                retry += group
                continue
            for j in group:
                r = replies.get(json.dumps(items[j].get("id")))
                if r is None:
                    last = url + ": no reply for request " + json.dumps(items[j].get("id"))
                    retry.append(j)
                    continue
                out[j] = r
                if soft(r):
                    last = url + ": " + json.dumps(r["error"])
                    retry.append(j)
        pending = retry
        if not pending:
            break
    for j in pending:
        if out[j] is None:
            out[j] = {"jsonrpc": "2.0", "id": items[j].get("id"),
                      "error": {"code": -32000, "message": "all RPC endpoints failed; last: " + last}}
    return out

class H(BaseHTTPRequestHandler):
    def log_message(self, *args): pass
    def reply(self, code, obj):
        body = json.dumps(obj).encode()
        self.send_response(code)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)
    def do_POST(self):
        raw = self.rfile.read(int(self.headers.get("Content-Length") or 0))
        try:
            req = json.loads(raw)
        except ValueError:
            return self.reply(400, {"jsonrpc": "2.0", "id": None, "error": {"code": -32700, "message": "parse error"}})
        items = [req] if isinstance(req, dict) else req
        if not isinstance(items, list) or not items or not all(isinstance(x, dict) for x in items):
            return self.reply(400, {"jsonrpc": "2.0", "id": None, "error": {"code": -32600, "message": "invalid request"}})
        out = relay(items)
        self.reply(200, out[0] if isinstance(req, dict) else out)
    def do_GET(self):
        self.reply(404, {"error": "not found"})

ThreadingHTTPServer(("127.0.0.1", int(sys.argv[1])), H).serve_forever()
"""

def rpc_call(url, method, params, timeout=30):
    body = {"jsonrpc": "2.0", "id": 1, "method": method, "params": params}
    req = urllib.request.Request(url, json.dumps(body).encode(),
                                 {"Content-Type": "application/json", "User-Agent": "quickstart/1.0"})
    # Loopback traffic bypasses any proxy in the environment; remote endpoints honour it.
    handler = urllib.request.ProxyHandler({}) if "127.0.0.1" in url else urllib.request.ProxyHandler()
    with urllib.request.build_opener(handler).open(req, timeout=timeout) as r:
        return json.load(r)

def start_rpc_proxy(c):
    if alive(c, "rpc-proxy"):
        return
    free_ports([RPC_PROXY])
    (state / "rpc-proxy.py").write_text(RPC_PROXY_SERVER)
    spawn(c, "rpc-proxy", [sys.executable, "-I", state / "rpc-proxy.py", str(RPC_PROXY), json.dumps(RPC_ENDPOINTS)],
          clean_env())
    for _ in range(50):
        try:
            rpc_call(f"http://127.0.0.1:{RPC_PROXY}", "eth_chainId", [], 2)
            return
        except (OSError, ValueError):
            time.sleep(.1)
    fail("RPC proxy did not start; see .quickstart/rpc-proxy.log")

def probe_rpc(url):
    # Checked before graph-node starts, so a dead or non-archive endpoint fails here, not mid-index.
    where = "RPC endpoint " + str(urllib.parse.urlsplit(url).hostname)
    weth = "0xC02aaA39b223FE8D0A0e5C4F27eAD9083C756Cc2"
    try:
        chain = rpc_call(url, "eth_chainId", [])
        if chain.get("result") != "0x1":
            fail(where + " is not Ethereum mainnet: " + json.dumps(chain.get("result", chain.get("error")))[:200])
        logs = rpc_call(url, "eth_getLogs", [{"fromBlock": hex(HISTORIC_BLOCK), "toBlock": hex(HISTORIC_BLOCK + 9),
                                               "address": weth}])
    except (OSError, ValueError, AttributeError) as e:
        fail(where + " is unreachable (" + type(e).__name__ + "); set RPC_URL to a working archive endpoint")
    if not isinstance(logs.get("result"), list):
        fail(where + " cannot serve historical eth_getLogs: " + json.dumps(logs.get("error", logs))[:200]
             + "; set RPC_URL to a working archive endpoint")
    print(where + " answers eth_chainId and historical eth_getLogs", flush=True)

def payload():
    if window.exists():
        return json.loads((state / "fixture.json").read_text())
    raw = script.read_text()
    opener = "\n: <<'QUICKSTART_PAYLOAD'\n"
    if opener not in raw:
        fail("quickstart script has no subgraph payload")
    import zlib
    blob = raw.split(opener, 1)[1].split("\nQUICKSTART_PAYLOAD\n", 1)[0]
    return json.loads(zlib.decompress(base64.b64decode(blob)))

def launch(c, binary):
    if c.get("proxy"):
        start_rpc_proxy(c)
    env = clean_env()
    env.update({
        "POSTGRES_URL": f"postgresql://graph:{c['password']}@127.0.0.1:{PG}/graph",
        "ETHEREUM_RPC": c.get("tune_network", "mainnet") + ":" + c["rpc"],
        "ETHEREUM_REORG_THRESHOLD": "10",
        "GRAPH_ETHEREUM_MAX_BLOCK_RANGE_SIZE": "1000",
        "ETHEREUM_POLLING_INTERVAL": "5000",
    })
    env.update(c.get("tune_env", {}))
    spawn(c, "node", [root / binary, "--ipfs", f"http://127.0.0.1:{IPFS}",
                      "--http-port", str(HTTP), "--admin-port", str(ADMIN),
                      "--index-node-port", str(INDEX), "--metrics-port", str(METRICS),
                      "--graphman-port", str(MANAGER)], env)
    deadline = time.time() + 120
    while time.time() < deadline:
        if not alive(c, "node"):
            fail("graph-node exited; see .quickstart/node.log")
        try:
            # An intentionally empty request only checks whether the admin API responds.
            post(ADMIN, "/", {"jsonrpc": "2.0", "id": 1, "method": "subgraph_deploy", "params": {}}, 2)
            print("graph-node is ready", flush=True)
            return
        except (OSError, ValueError):
            time.sleep(.3)
    fail("graph-node did not start; see .quickstart/node.log")

def node_step():
    c = config()
    if os.environ.get("RPC_URL"):
        c["rpc"], c["proxy"] = os.environ["RPC_URL"], False
    else:
        c["rpc"], c["proxy"] = f"http://127.0.0.1:{RPC_PROXY}", True
        start_rpc_proxy(c)
    save(c)
    probe_rpc(c["rpc"])
    p = payload()
    for cid, encoded in p["files"].items():
        if hashlib.sha256(base64.b64decode(encoded)).hexdigest() != p["sha256"][cid]:
            fail("bundled subgraph checksum mismatch")
    (state / "subgraph.json").write_text(json.dumps(p))
    (state / "ipfs.py").write_text(SERVER)
    free_ports([IPFS, HTTP, ADMIN, INDEX, METRICS])
    spawn(c, "ipfs", [sys.executable, state / "ipfs.py", state / "subgraph.json", str(IPFS)], clean_env())
    for _ in range(50):
        try:
            post(IPFS, "/api/v0/version", {}, 1)
            break
        except (OSError, ValueError):
            time.sleep(.1)
    launch(c, "graph-node")

def deploy_step():
    # subgraph_create is idempotent: an existing name without a deployment is reused.
    admin("subgraph_create", {"name": "quickstart"})
    try:
        r = admin("subgraph_deploy", {"name": "quickstart", "ipfs_hash": CID, "version_label": "v1"})
    except BaseException:
        # Remove the name so that a retry starts clean.
        try:
            admin("subgraph_remove", {"name": "quickstart"})
        except BaseException as e:
            print("Cleanup failed: " + str(e), file=sys.stderr)
        raise
    print(json.dumps(r), flush=True)

def query_once():
    return post(HTTP, "/subgraphs/name/quickstart", {"query": QUERY}, 10)

def query_step():
    c = config()
    deadline = time.time() + 240
    last = None
    while time.time() < deadline:
        if not alive(c, "node"):
            fail("graph-node exited; see .quickstart/node.log")
        try:
            last = query_once()
            d = last.get("data") or {}
            m = d.get("_meta") or {}
            if m.get("hasIndexingErrors"):
                fail("subgraph has indexing errors; see .quickstart/node.log")
            if (window.exists() or d.get("gravatars")) and m.get("block", {}).get("number", 0) >= END:
                print(json.dumps(last, indent=2))
                (state / "result.json").write_text(json.dumps(last, indent=2))
                return
        except (OSError, ValueError):
            pass
        time.sleep(.5)
    fail("timed out waiting for subgraph data; see .quickstart/node.log")

def prepare_rollback():
    config()
    with urllib.request.urlopen(
        "https://auth.docker.io/token?service=registry.docker.io&scope=repository:graphprotocol/graph-node:pull",
        timeout=30) as r:
        token = json.load(r)["token"]
    layer = state / "stock-layer.tar.gz"
    download("https://registry-1.docker.io/v2/graphprotocol/graph-node/blobs/sha256:" + STOCK_LAYER,
             layer, STOCK_LAYER, headers=("Authorization: Bearer " + token,))
    tmp = state / "stock-extract"
    tmp.mkdir(exist_ok=True)
    run(["tar", "-xzf", layer, "-C", tmp, "usr/local/bin/graph-node"])
    binary = tmp / "usr/local/bin/graph-node"
    if digest(binary) != STOCK_SHA:
        fail("stock graph-node SHA256 mismatch")
    shutil.copyfile(binary, root / "graph-node.stock")
    os.chmod(root / "graph-node.stock", 0o755)
    shutil.rmtree(tmp)
    layer.unlink()
    run([root / "graph-node.stock", "--version"])

def tune_restart():
    c = config()
    stop_process(c, "node")
    launch(c, "graph-node")
    query_step()

def rollback():
    c = config()
    stock = root / "graph-node.stock"
    if not stock.exists() or digest(stock) != STOCK_SHA:
        fail("prepare rollback first to download and verify stock graph-node")
    stop_process(c, "node")
    c.pop("tune_env", None)
    # Remove only the overrides installed by tune, preserving the original cluster.
    if c.get("tune_pg"):
        (state / "pg/tune.conf").write_text("")
        run([Path(c["pgbin"]) / "pg_ctl", "-D", state / "pg", "-l", state / "postgres.log",
             "-m", "fast", "-w", "restart"], env=clean_env(), stdout=sp.DEVNULL)
        del c["tune_pg"]
        save(c)
    previous = root / "graph-node.bloodrust"
    if not previous.exists():
        os.link(root / "graph-node", previous)
    tmp = root / ".graph-node.next"
    if tmp.exists():
        tmp.unlink()
    os.link(stock, tmp)
    os.replace(tmp, root / "graph-node")
    launch(c, "graph-node")
    query_step()

def stop_all():
    c = config()
    stop_process(c, "node")
    stop_process(c, "ipfs")
    stop_process(c, "rpc-proxy")
    pg = Path(c.get("pgbin", "/nonexistent"))
    if (state / "pg/postmaster.pid").exists():
        status = sp.run([str(pg / "pg_ctl"), "-D", str(state / "pg"), "status"],
                        env=clean_env(), stdout=sp.DEVNULL, stderr=sp.DEVNULL)
        if status.returncode == 0:
            run([pg / "pg_ctl", "-D", state / "pg", "-m", "fast", "-w", "stop"], env=clean_env())
    print("Quickstart services stopped. Data remains in .quickstart; remove this demo directory when no longer needed.")

def export_docker():
    dest = root / ".docker-subgraph"
    dest.mkdir(mode=0o755, exist_ok=False)
    os.chmod(dest, 0o755)
    # Listen inside the container; publish no host port for this service.
    server = SERVER.replace('ThreadingHTTPServer(("127.0.0.1", int(sys.argv[2]))',
                            'ThreadingHTTPServer(("0.0.0.0", int(sys.argv[2]))')
    (dest / "ipfs.py").write_text(server)
    (dest / "subgraph.json").write_text(json.dumps(payload()))
    for p in dest.iterdir():
        os.chmod(p, 0o644)
    print("Subgraph files exported to .docker-subgraph")

steps = [("download", download_step), ("postgres", postgres_step), ("node", node_step),
         ("deploy", deploy_step), ("query", query_step)]
actions = dict(steps, **{"tune-restart": tune_restart})
actions.update({"prepare-rollback": prepare_rollback, "rollback": rollback, "stop": stop_all, "export-docker": export_docker})
os.umask(0o077)
if action == "start":
    if state.exists():
        fail("this directory already contains .quickstart; use a new empty directory")
    began = time.time()
    try:
        for name, fn in steps:
            t = time.time()
            print(time.strftime("%Y-%m-%d %H:%M:%S %Z") + " starting " + name, flush=True)
            fn()
            print(f"{name} finished in {time.time() - t:.2f} s", flush=True)
        print(f"First query completed in {time.time() - began:.2f} s", flush=True)
    except BaseException:
        if (state / "config.json").exists():
            try:
                stop_all()
            except BaseException as e:
                print("Cleanup failed: " + str(e), file=sys.stderr)
        raise
elif action in actions:
    actions[action]()
else:
    fail("usage: bash quickstart.sh [start|download|postgres|node|deploy|query|prepare-rollback|rollback|stop]")
PY
