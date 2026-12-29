"""Read-only quickstart profiler and scratch Gravatar comparison."""
import argparse
import hashlib
import json
import resource
import os
from pathlib import Path
import re
import secrets
import shutil
import statistics
import subprocess as sp
import sys
import time
import urllib.error
import urllib.request

import yaml

QUICK = Path(__file__).with_name("quickstart.sh").resolve()
RPC = "https://gateway.tenderly.co/public/mainnet"
START, END = 6175295, 6179190
CID = "QmZt322er3sAga3mqrdSodppQLspHuqytwQBYvENt2Jd8H"
RELEASE = "ff74de99bc41725fb730f2f33648f93e048569b29e65012c2563058c2ff34389"
STOCK = "218bb0e23ba00e2ec51b8c5161d944da9768d763b65f91fc2901c4ae22581eaa"


def write(path, value):
    path.write_text(json.dumps(value, indent=2, sort_keys=True) + "\n")


def host(vm):
    cpu = Path("/proc/cpuinfo").read_text()
    ram = int(Path("/proc/meminfo").read_text().split()[1]) // 1024
    threads = len(os.sched_getaffinity(0))
    memory = ram
    root = Path("/sys/fs/cgroup")
    path = next((line[3:] for line in Path("/proc/self/cgroup").read_text().splitlines()
                 if line.startswith("0::")), "/")
    group = root / path.lstrip("/")
    for p in (group, *group.parents):
        if p == root.parent:
            break
        for key in ("cpu.max", "memory.max"):
            limit = p / key
            if limit.exists():
                n, *period = limit.read_text().split()
                if n != "max":
                    if period:
                        threads = min(threads, max(1, int(n) // int(period[0])))
                    else:
                        memory = min(memory, int(n) // 1048576)
    disks = json.loads(sp.check_output(["lsblk", "-Jdn", "-o", "NAME,TYPE,TRAN,ROTA"]))
    devices = [d for d in disks["blockdevices"] if d["type"] == "disk"]
    nvme = bool(devices) and all(d["tran"] == "nvme" and not d["rota"] for d in devices)
    return dict(model=re.search(r"model name\s*:\s*(.*)", cpu)[1],
                physical_cores=len({(c.get("physical id"), c.get("core id"))
                                    for section in cpu.strip().split("\n\n")
                                    if (c := dict(re.findall(r"^([^:\n]+?)\s*:\s*(.*)$", section, re.M)))}),
                logical=os.cpu_count(), ram_mb=ram, disks=devices,
                threads=min(4, threads) if vm else threads,
                memory_mb=min(8192, memory) if vm else memory,
                nvme=nvme and not vm, vm_profile=vm)


def request(url, data=None):
    req = urllib.request.Request(url, None if data is None else json.dumps(data).encode(),
                                 {"Content-Type": "application/json"})
    with urllib.request.urlopen(req, timeout=15) as response:
        return response.read()


def probe(url):
    samples = []
    status = "ok"
    for i in range(2):
        t = time.monotonic()
        try:
            result = json.loads(request(url, dict(jsonrpc="2.0", id=i, method="eth_chainId", params=[])))
            if not result.get("result"):
                status = "rpc error"
                break
        except urllib.error.HTTPError as e:
            status = str(e.code)
            break
        except (OSError, ValueError):
            status = "unavailable"
            break
        samples.append(round(1000 * (time.monotonic() - t)))
        if not i:
            time.sleep(.25)
    return dict(status=status, latency_ms=statistics.median(samples) if samples else None,
                samples=len(samples), load=os.getloadavg())


def config(root):
    return json.loads((root / ".quickstart/config.json").read_text())


def sql(root, query):
    c = config(root)
    env = dict(PATH=os.environ["PATH"], PGPASSWORD=c["password"],
               PGOPTIONS="-c default_transaction_read_only=on -c statement_timeout=5000")
    return sp.check_output([Path(c["pgbin"]) / "psql", "-XAtw", "-h", "127.0.0.1",
                            "-p", "55441", "-U", "graph", "-d", "graph", "-c", query],
                           env=env, text=True, stderr=sp.DEVNULL).strip()


def writes(root):
    return json.loads(sql(root, """
        select coalesce(json_object_agg(schemaname,n),'{}') from
        (select schemaname,sum(n_tup_ins+n_tup_upd+n_tup_del) n
         from pg_stat_user_tables group by schemaname) t"""))


def scan(root, vm=False, rpc=None):
    settings = json.loads(sql(root, """
        select json_object_agg(name,current_setting(name)) from pg_settings
        where name in ('server_version','shared_buffers','work_mem','max_connections',
        'wal_level','max_wal_size','checkpoint_timeout','checkpoint_completion_target',
        'effective_io_concurrency')"""))
    rows = json.loads(sql(root, """
        select coalesce(json_agg(t),'[]') from
        (select d.subgraph, s.name, h.entity_count, m.raw_yaml
         from subgraphs.deployment d join subgraphs.head h using(id)
         join subgraphs.subgraph_manifest m using(id)
         join public.deployment_schemas s using(id) order by d.id) t"""))
    before = writes(root)
    start = time.monotonic()
    latency = probe(rpc or config(root)["rpc"])
    time.sleep(1)
    after = writes(root)
    elapsed = time.monotonic() - start
    try:
        metrics = request("http://127.0.0.1:45440/metrics").decode()
    except OSError:
        metrics = ""
    for row in rows:
        manifest = yaml.safe_load(row.pop("raw_yaml") or "") or {}
        sources = manifest.get("dataSources", []) + manifest.get("templates", [])
        row["handlers"] = {k: sum(len(s.get("mapping", {}).get(k, [])) for s in sources)
                           for k in ("blockHandlers", "callHandlers", "eventHandlers")}
        row["files"] = sum(s["kind"].startswith("file/") for s in sources)
        name = row.pop("name")
        row["writes_per_second"] = round((after.get(name, 0) - before.get(name, 0)) / elapsed, 2)

        def count(metric):
            return sum(float(line.split()[-1]) for line in metrics.splitlines()
                       if line.startswith("deployment_" + metric + "_execution_time_count{")
                       and row["subgraph"] in line)

        calls, other = count("eth_call"), count("host_fn")
        row["eth_call_share"] = calls / (calls + other) if calls + other else None
        row["share_source"] = "host histograms" if calls + other else "unavailable"
        row["manifest_available"] = bool(manifest)
    return dict(host=host(vm), postgres=settings, rpc=latency, deployments=rows,
                native_marker=b"GRAPH_NATIVE_HANDLERS" in (root / "graph-node").read_bytes())


def decide(profile, adviser=None):
    h, pg, rpc = (profile[k] for k in ("host", "postgres", "rpc"))
    ram, cpu = h["memory_mb"], h["threads"]
    max_conn = int(pg["max_connections"])
    if ram < 1024 or max_conn < 20:
        raise ValueError("insufficient headroom")
    slow = rpc["status"] != "ok" or rpc["latency_ms"] > 500
    heavy = any(d["handlers"]["callHandlers"] or d["handlers"]["blockHandlers"]
                or (d["eth_call_share"] or 0) > .25 for d in profile["deployments"])
    interval = 10000 if slow else 5000
    reason = f"RPC {rpc['status']}, median {rpc['latency_ms']} ms"
    if adviser and rpc["status"] == "unavailable":
        reply = json.loads(sp.check_output([adviser], input=json.dumps({
            "task": "Choose polling_ms from 10000 or 15000 for unavailable RPC",
            "threads": cpu, "memory_mb": ram}), text=True, timeout=30, stderr=sp.DEVNULL))
        if type(reply.get("polling_ms")) is int and reply["polling_ms"] in (10000, 15000):
            interval = reply["polling_ms"]
            reason += ", bounded local adviser choice"
    env = {"STORE_CONNECTION_POOL_SIZE": min(max_conn // 4, max(5, cpu * 2), 32),
           "GRAPH_QUERY_CACHE_MAX_MEM": min(1024, ram // 32),
           "ETHEREUM_POLLING_INTERVAL": interval,
           "GRAPH_ETHEREUM_MAX_BLOCK_RANGE_SIZE": 500 if heavy or slow else 1000,
           "GRAPH_STORE_WRITE_BATCH_MEMOIZE": "true"}
    postgres = {"shared_buffers": f"{min(8192, ram // 4)}MB",
                "work_mem": f"{max(1, min(32, ram // (8 * max_conn)))}MB",
                "effective_io_concurrency": 200 if h["nvme"] else 16}
    reasons = [
        f"Pool capped at 32 and a quarter of {max_conn} connections for {cpu} usable threads.",
        f"Reserve 1/32 of {ram} MiB for query cache (up to 1024), 1/4 for shared buffers (up to 8192).",
        f"Budget work memory across {max_conn} connections and eight operations per connection.",
        f"Use {'NVMe' if h['nvme'] else 'conservative disk'} concurrency from transport and profile.",
        f"Poll every {interval} ms given {reason}. Halve the 1000 block range for slow RPC or heavy handlers (heavy={heavy}).",
        f"Keep write batch memoization for {len(profile['deployments'])} deployments and built-in Wasm paths. "
        f"Native marker={profile['native_marker']}. No audited native mapping, so leave native handlers unset."]
    return dict(env=env, postgres=postgres, reasons=reasons)


def gate(runs):
    ref = runs["stock"]
    return bool(re.fullmatch("0x[0-9a-f]{64}", ref["poi"] or "")
                and re.fullmatch("0x[0-9a-f]{64}", ref["hash"] or "")
                and all(runs[k]["end"] == END and runs[k]["hash"] == ref["hash"]
                        and runs[k]["poi"] == ref["poi"] for k in ("stock", "baseline", "tuned")))


def quick(root, action, **extra):
    env = {k: v for k, v in os.environ.items() if not k.startswith(("GRAPH_", "RPC_URL", "STORE_CONNECTION_POOL_SIZE"))}
    sp.run(["bash", QUICK, action], cwd=root, env={**env, **extra}, check=True,
           stdout=sp.DEVNULL, stderr=sp.DEVNULL, timeout=300)


def check_load():
    load = os.getloadavg()
    if (Path.home() / "orchestra/state/bench-exclusive").exists() or load[0] > .8 * os.cpu_count():
        raise RuntimeError("benchmark host busy")
    return load


def digest(binary):
    return hashlib.sha256(binary.read_bytes()).hexdigest()


def head(root):
    return sql(root, "select block_number||':'||encode(block_hash,'hex')||':'||entity_count from subgraphs.head")


def proof(root):
    number, block, entities = head(root).split(":")
    if int(number) != END:
        raise RuntimeError("unexpected head")
    query = f'{{proofOfIndexing(subgraph:"{CID}",blockNumber:{END},blockHash:"0x{block}")}}'
    result = json.loads(request("http://127.0.0.1:45430/graphql", {"query": query}))
    return dict(end=int(number), hash="0x" + block, entities=int(entities),
                poi=result["data"]["proofOfIndexing"])


def snapshot(root):
    data = json.loads(request("http://127.0.0.1:45400/subgraphs/name/quickstart", {
        "query": "{ gravatars(first:1000, orderBy:id) { id owner displayName imageUrl } }"}))
    if data.get("errors") or not data["data"]["gravatars"]:
        raise RuntimeError("empty snapshot")
    return dict(**proof(root), result_sha256=hashlib.sha256(
        json.dumps(data["data"], sort_keys=True).encode()).hexdigest())


def rollback(root):
    if not (root / ".tune-scratch").exists():
        raise ValueError("not a tune scratch directory")
    before = snapshot(root)
    if not (root / "graph-node.stock").exists():
        quick(root, "prepare-rollback")
    load = check_load()
    start = time.monotonic()
    quick(root, "rollback")
    seconds = time.monotonic() - start
    after = snapshot(root)
    if before != after or not after["poi"] or digest(root / "graph-node") != STOCK:
        raise RuntimeError("rollback verification failed")
    return dict(seconds=seconds, load=load, final_load=check_load(), before=before, after=after)


def replay(root, binary, stock, url, env):
    root.mkdir(mode=0o700)
    state = root / ".quickstart"
    state.mkdir()
    write(state / "config.json", dict(password=secrets.token_hex(16), rpc=url))
    (root / ".tune-scratch").touch()
    shutil.copy(binary, root / "graph-node")
    shutil.copy(stock, root / "graph-node.stock")
    if env:
        (root / "graph-node").rename(root / "release")
        wrapper = root / "graph-node"
        wrapper.write_text("#!/bin/sh\n" + "".join(f"export {k}={v}\n" for k, v in env.items())
                           + 'exec ./release "$@"\n')
        wrapper.chmod(0o700)
    quick(root, "postgres")
    quick(root, "node")
    pid = config(root)["node"]["pid"]
    lsn = sql(root, "select pg_current_wal_insert_lsn()")
    load = check_load()
    t = time.monotonic()
    quick(root, "deploy")
    quick(root, "query")
    elapsed = time.monotonic() - t
    rss = int(re.search(r"VmHWM:\s*(\d+)", Path(f"/proc/{pid}/status").read_text())[1])
    wal = int(sql(root, f"select pg_wal_lsn_diff(pg_current_wal_insert_lsn(),'{lsn}')"))
    return dict(seconds=elapsed, blocks_s=(END - START + 1) / elapsed, peak_kib=rss,
                wal_bytes=wal, load=load, final_load=check_load(), **proof(root))


def proxy():
    from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
    from threading import Thread, Lock

    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *args):
            pass

        def do_POST(self):
            try:
                if self.server.limited:
                    self.send_error(429)
                    return
                payload = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
                batch = isinstance(payload, list)
                answers = []
                for item in payload if batch else [payload]:
                    with self.server.lock:
                        self.server.total += 1
                        self.server.calls += item["method"] == "eth_call"
                    if item["method"] == "eth_blockNumber":
                        answer = dict(jsonrpc="2.0", id=item["id"], result=hex(END))
                    else:
                        if item["method"] == "eth_getBlockByNumber" and item["params"][0] == "latest":
                            item["params"][0] = hex(END)
                        answer = json.loads(request(RPC, item))
                    answers.append(answer)
                body = json.dumps(answers if batch else answers[0]).encode()
                self.send_response(200)
                self.send_header("Content-Type", "application/json")
                self.end_headers()
                self.wfile.write(body)
            except urllib.error.HTTPError as error:
                if error.code == 429:
                    self.server.limited = True
                self.send_error(error.code)
            except Exception:
                self.send_error(502)

    server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    server.lock = Lock()
    server.total = server.calls = 0
    server.limited = False
    Thread(target=server.serve_forever, daemon=True).start()
    return server


def bench(args):
    binary, stock = args.binary.resolve(), args.stock.resolve()
    if digest(binary) != RELEASE or digest(stock) != STOCK:
        raise ValueError("binary digest")
    check_load()
    out = args.output.resolve()
    out.mkdir(mode=0o700)
    if args.vm:
        soft, hard = resource.getrlimit(resource.RLIMIT_AS)
        limit = 8 * 1024**3
        resource.setrlimit(resource.RLIMIT_AS, (min(soft, limit) if soft >= 0 else limit, hard))
        os.environ["MALLOC_ARENA_MAX"] = "2"
        os.sched_setaffinity(0, sorted(os.sched_getaffinity(0))[:4])
    server = proxy()
    url = f"http://127.0.0.1:{server.server_port}"
    receipt = dict(start=START, deployment=CID, runs={}, bench_exclusive=False, accepted=False)
    plan = None
    try:
        for name in ("baseline", "stock", "tuned"):
            print(name, flush=True)
            root = out / name
            try:
                receipt["runs"][name] = replay(root, stock if name == "stock" else binary,
                                               stock, url, plan["env"] if name == "tuned" else {})
                write(out / "receipt.json", receipt)
                if name == "baseline":
                    if server.limited:
                        raise RuntimeError("rate limited")
                    profile = scan(root, args.vm, RPC)
                    with server.lock:
                        if len(profile["deployments"]) == 1 and server.total:
                            profile["deployments"][0].update(
                                eth_call_share=server.calls / server.total,
                                share_source="single deployment RPC requests including ingestion")
                    write(out / "profile.json", profile)
                    if profile["rpc"]["status"] == "429":
                        raise RuntimeError("rate limited")
                    plan = decide(profile, args.adviser)
                    write(out / "plan.json", plan)
                if name == "tuned":
                    receipt["accepted"] = gate(receipt["runs"])
                    receipt["rollback"] = json.loads(sp.check_output(
                        [sys.executable, Path(__file__).resolve(), "rollback"], cwd=root))
                    write(out / "receipt.json", receipt)
            finally:
                if (root / ".quickstart/config.json").exists():
                    quick(root, "stop")
    finally:
        server.shutdown()
        server.server_close()
    if server.limited:
        raise RuntimeError("RPC rate limited")
    if not receipt["accepted"]:
        raise RuntimeError("proof mismatch")
    (out / "verified.env").write_text("".join(f"{k}={v}\n" for k, v in plan["env"].items()))


def main():
    parser = argparse.ArgumentParser(prog="tune.sh", description=__doc__)
    commands = parser.add_subparsers(dest="action", required=True)
    for name in ("scan", "decide", "bench", "rollback"):
        sub = commands.add_parser(name)
        if name in ("scan", "bench"):
            sub.add_argument("--vm", action="store_true")
        if name in ("decide", "bench"):
            sub.add_argument("--adviser", help="trusted local model executable")
        if name == "decide":
            sub.add_argument("profile", type=Path)
        if name == "bench":
            for key in ("binary", "stock", "output"):
                sub.add_argument("--" + key, type=Path, required=True)
    args = parser.parse_args()
    os.umask(0o077)
    if args.action == "bench":
        bench(args)
    elif args.action == "decide":
        print(json.dumps(decide(json.loads(args.profile.read_text()), args.adviser), indent=2))
    else:
        print(json.dumps(scan(Path.cwd(), args.vm) if args.action == "scan" else rollback(Path.cwd()), indent=2))


if __name__ == "__main__":
    try:
        main()
    except Exception as error:
        reason = str(error) if type(error) is RuntimeError else type(error).__name__
        sys.exit(f"Tune failed ({reason}). Check scratch state and dependencies.")
