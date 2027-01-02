#!/usr/bin/env bash
set -euo pipefail
# Keep the kit copyable as one file. Only --fixture needs the repo alongside it.
umask 077
mkdir -p "$PWD/.tmp-demo"
work=$(mktemp -d "$PWD/.tmp-demo/run.XXXXXXXX")
trap 'rm -rf -- "$work"; rmdir "$PWD/.tmp-demo" 2>/dev/null || true' EXIT
trap 'kill -TERM "$worker" 2>/dev/null || true; wait "$worker" || true; exit 130' INT TERM
python3 -I -u - "$work" "$0" "$@" <<'PY' &
import argparse
import atexit
import json
import os
from pathlib import Path
import re
import secrets
import signal
import socket
import subprocess as sp
import sys
import time
import urllib.request

# Avoid including credentials from subprocess arguments or URLs in exceptions.
def report_error(kind, error, traceback):
    print(error if kind is RuntimeError else kind.__name__ + " during shadow run", file=sys.stderr)

sys.excepthook = report_error
work = Path(sys.argv[1])
src = Path(sys.argv[2]).resolve().parent / "poi_oracle"
parser = argparse.ArgumentParser(prog=sys.argv[2], description="Race two disposable graph-node instances on Linux")
parser.add_argument("deployment", nargs="?", help="IPFS CID or local IPFS CAR archive")
parser.add_argument("--network")
parser.add_argument("--graft-base", help="base deployment CID to index through --start")
parser.add_argument("--start", type=int)
parser.add_argument("--end", type=int)
parser.add_argument("--fixture", action="store_true")
parser.add_argument("--docker", action="store_true", help="run both graph-node binaries in containers")
parser.add_argument("--timeout", type=int, default=600)
args = parser.parse_args(sys.argv[3:])
rpc = os.getenv("RPC_URL")
if not args.fixture and not (args.deployment and rpc and args.network and
                             args.start is not None and args.end and 0 <= args.start < args.end):
    parser.error("set RPC_URL and supply CID or CAR, --network, --start and --end")
bins = [Path(os.getenv(k, "")).resolve() for k in ("STOCK_BIN", "BLOOD_BIN")]
modules = Path(os.getenv("NODE_MODULES", "node_modules")).resolve()
if not all(p.is_file() and os.access(p, os.X_OK) for p in bins):
    parser.error("STOCK_BIN and BLOOD_BIN must be executable files")
solc = Path.home() / ".svm/0.8.28/solc-0.8.28"
if args.deployment and Path(args.deployment).is_file():
    args.deployment = str(Path(args.deployment).resolve())
env = dict(PATH=os.environ["PATH"], HOME=str(work), LANG="C", NO_PROXY="localhost,127.0.0.1")
for key in ("TMPDIR", "IPFS_PATH", "XDG_RUNTIME_DIR", "XDG_CACHE_HOME", "NPM_CONFIG_CACHE"):
    path = work / key.lower()
    path.mkdir(mode=0o700)
    env[key] = str(path)
os.environ.clear()
os.environ.update(env)
os.chdir(work)
children = []
containers = []

def cleanup():
    for name in containers:
        sp.run(["docker", "rm", "-f", name], stdout=sp.DEVNULL, stderr=sp.DEVNULL)
    for child in reversed(children):
        if child.poll() is None:
            child.terminate()
            try:
                child.wait(10)
            except sp.TimeoutExpired:
                child.kill()
                child.wait()

atexit.register(cleanup)
signal.signal(signal.SIGTERM, lambda *_: sys.exit(143))

def run(*cmd, data=None):
    result = sp.run(cmd, text=True, input=data, capture_output=True)
    if result.returncode:
        raise RuntimeError(f"{Path(cmd[0]).name} failed during shadow setup or polling")
    return result.stdout.strip()

def spawn(*cmd, **extra):
    proc = sp.Popen(cmd, env={**os.environ, **extra}, stdout=sp.DEVNULL, stderr=sp.DEVNULL)
    children.append(proc)
    return proc

ports = set()
def port():
    while True:
        with socket.socket() as sock:
            sock.bind(("", 0))
            number = str(sock.getsockname()[1])
            if number not in ports:
                ports.add(number)
                return number

def url(p):
    return "http://127.0.0.1:" + p

def post(endpoint, payload):
    req = urllib.request.Request(endpoint, json.dumps(payload).encode(),
                                 {"Content-Type": "application/json"})
    with urllib.request.urlopen(req, timeout=30) as resp:
        result = json.load(resp)
    if "error" in result or result.get("errors"):
        sys.exit("RPC or GraphQL request failed: " + payload.get("method", "proofOfIndexing"))
    return result

def call(endpoint, method, params):
    return post(endpoint, dict(jsonrpc="2.0", id=1, method=method, params=params))["result"]

def ready(child, check):
    for _ in range(300):
        if child.poll() is not None:
            sys.exit("Service failed during startup: " + Path(child.args[0]).name)
        try:
            check()
            return
        except (OSError, RuntimeError):
            time.sleep(.1)
    sys.exit("Service startup timeout")

pg = port()
password = secrets.token_hex(24)
os.environ.update(PGHOST="127.0.0.1", PGPORT=pg, PGUSER="shadow", PGPASSWORD=password)
run("initdb", "-D", "pg", "-U", "shadow", "-A", "scram-sha-256", "--pwfile=/dev/stdin",
    "--locale=C", "-E", "UTF8", data=password + "\n")
db = spawn("postgres", "-D", "pg", "-h", "127.0.0.1", "-p", pg,
           "-k", "", "-c", "max_connections=400", "-c", "shared_preload_libraries=pg_stat_statements")
def sql(name, query):
    return run("psql", "-XAt", "-v", "ON_ERROR_STOP=1", "-d", name, "-c", query)
ready(db, lambda: sql("postgres", "select 1"))
api = port()
offline = args.fixture or Path(args.deployment).is_file()
run("ipfs", "init", "--empty-repo", "--profile=test" if offline else "--profile=server")
run("ipfs", "config", "Addresses.API", "/ip4/127.0.0.1/tcp/" + api)
run("ipfs", "config", "Addresses.Gateway", "")
run("ipfs", "config", "--json", "Addresses.Swarm", '["/ip4/0.0.0.0/tcp/0"]')
if not args.fixture and offline:
    run("ipfs", "dag", "import", args.deployment)
    args.deployment, = run("ipfs", "pin", "ls", "--type=recursive", "--quiet").splitlines()
daemon = spawn("ipfs", "daemon", *(["--offline"] if offline else []))
ready(daemon, lambda: post(url(api) + "/api/v0/version", {}))

if args.fixture:
    p = port()
    rpc = url(p)
    chain = spawn("anvil", "--silent", "--port", p)
    ready(chain, lambda: call(rpc, "eth_blockNumber", []))
    Path("src").mkdir()
    Path("src/Token.sol").write_bytes((src / "Token.sol").read_bytes())
    code = run("forge", "inspect", "--root", ".", "--use", solc if solc.exists() else "0.8.28", "Token", "bytecode")
    selector = run("cast", "sig", "batch(uint256,uint256)")
    address, first, last = run(sys.executable, "-I", src / "gen_chain.py", rpc, code,
                               "500", "20", selector[2:]).split()
    args.network, args.start, args.end = "localnet", int(first), int(last)
    for file in ("schema.graphql", "mapping.ts", "Token.json"):
        Path(file).write_bytes((src / file).read_bytes())
    template = (src / "subgraph.template.yaml").read_text()
    Path("subgraph.yaml").write_text(template.replace("@ADDRESS@", address)
                                     .replace("@START@", first).replace("@END@", last))
    Path("node_modules").symlink_to(modules)
    graph = modules / ".bin/graph"
    run(graph, "codegen", "--skip-migrations")
    output = run(graph, "build", "--ipfs", url(api))
    args.deployment = re.findall(r"Qm\w{44}", output)[-1]

cid = args.deployment
if not re.fullmatch(r"[a-zA-Z0-9]+", cid):
    parser.error("expected a CID or single-root CAR")
print(f"{args.network} | {cid} | blocks {args.start}..{args.end}")
nodes = {}
for name, binary in zip(("stock", "bloodrust"), bins):
    run("createdb", name)
    for ext in ("pg_trgm", "btree_gist", "postgres_fdw", "pg_stat_statements"):
        sql(name, "create extension " + ext)
    admin, index = port(), port()
    cmd = [binary]
    if args.docker:
        container = work.name.strip(".") + "-" + name
        containers.append(container)
        cmd = ["docker", "run", "--rm", "--name", container, "--network=host",
               "-e", "POSTGRES_URL", "-e", "ETHEREUM_RPC", "--user", str(os.getuid()), "-v", f"{binary}:/node:ro", "debian:trixie-slim", "/node"]
    proc = spawn(*cmd, "--ipfs", url(api),
                 "--admin-port", admin, "--index-node-port", index,
                 "--http-port", port(), "--metrics-port", port(),
                 POSTGRES_URL=f"postgresql://shadow:{password}@127.0.0.1:{pg}/{name}",
                 ETHEREUM_RPC=args.network + ":" + rpc)
    ready(proc, lambda: call(url(admin), "subgraph_create", {"name": "shadow/test"}))
    pid = run("docker", "inspect", "-f", "{{.State.Pid}}", container) if args.docker else proc.pid
    nodes[name] = dict(admin=url(admin), index=url(index) + "/graphql", proc=proc,
                       path=Path(f"/proc/{pid}"), head=-1)

def head(name, deployment):
    return int(sql(name, "select coalesce(max(block_number), -1) from subgraphs.head "
                   "join subgraphs.deployment using (id) "
                   f"where subgraph = '{deployment}'"))

if args.graft_base:
    if not re.fullmatch(r"[a-zA-Z0-9]+", args.graft_base):
        parser.error("invalid graft base CID")
    for node in nodes.values():
        call(node["admin"], "subgraph_create", {"name": "shadow/base"})
        call(node["admin"], "subgraph_deploy", {"name": "shadow/base", "ipfs_hash": args.graft_base})
    deadline = time.monotonic() + args.timeout
    while True:
        heads = [head(name, args.graft_base) for name in nodes]
        print("Graft base | stock %d | bloodrust %d" % tuple(heads), file=sys.stderr)
        if min(heads) >= args.start:
            break
        if time.monotonic() > deadline:
            sys.exit("Graft base timed out")
        time.sleep(2)

def cpu(node):
    stat = (node["path"] / "stat").read_text().split()
    return (int(stat[13]) + int(stat[14])) / os.sysconf("SC_CLK_TCK")

for node in nodes.values():
    node["cpu"] = cpu(node)
    node["start"] = time.monotonic()
    call(node["admin"], "subgraph_deploy", {"name": "shadow/test", "ipfs_hash": cid})
next_update = 0
while not all("wall" in n for n in nodes.values()):
    for name, node in nodes.items():
        if node["proc"].poll() is not None or time.monotonic() - node["start"] > args.timeout:
            sys.exit(f"{name} exited or timed out at {node['head']}")
        if "wall" in node:
            continue
        node["head"] = head(name, cid)
        if node["head"] >= args.end:
            node["wall"] = time.monotonic() - node["start"]
            node["cpu"] = cpu(node) - node["cpu"]
            status = (node["path"] / "status").read_text()
            node["rss"] = int(re.search(r"VmHWM:\s+(\d+)", status)[1])
    if time.monotonic() >= next_update:
        print(" | ".join(f"{k:10} {n['head']:10}" for k, n in nodes.items()), file=sys.stderr)
        next_update = time.monotonic() + 1
    time.sleep(.1)

for n in nodes.values():
    n["rate"] = (n["head"] - args.start + (0 if args.graft_base else 1)) / n["wall"]
print(f"{'':16}{'STOCK':>12}{'BLOODRUST':>12}")
for label, key in [("Observed head", "head"), ("Wall seconds", "wall"), ("CPU seconds", "cpu"),
                   ("Blocks/s", "rate"), ("Peak RSS KiB", "rss")]:
    print(f"{label:16}" + "".join(format(n[key], "12.2f" if key in ("wall","cpu","rate") else "12d")
                                    for n in nodes.values()))
print("Block | Stock PoI | Bloodrust PoI | Result")
points = sorted({args.start + (args.end - args.start) * i // 4 for i in range(1, 5)})
matches = 0
for height in points:
    block = call(rpc, "eth_getBlockByNumber", [hex(height), False])["hash"]
    query = f'{{ proofOfIndexing(subgraph:"{cid}",blockNumber:{height},blockHash:"{block}") }}'
    proofs = [post(n["index"], {"query": query})["data"]["proofOfIndexing"] for n in nodes.values()]
    if not all(re.fullmatch(r"0x[0-9a-fA-F]{64}", proof or "") for proof in proofs):
        sys.exit(f"Missing or invalid proof at {height}")
    equal = proofs[0] == proofs[1]
    matches += equal
    print(height, *proofs, "MATCH" if equal else "MISMATCH", sep=" | ")
print(f"{matches}/{len(points)} MATCH")
sys.exit(int(matches != len(points)))
PY
worker=$!
wait "$worker"
