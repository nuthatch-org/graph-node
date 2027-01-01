#!/usr/bin/env python3
"""proofOfIndexing / publicProofsOfIndexing around the earliest retained block
after automatic pruning: upstream graph-node against a bloodrust candidate and,
optionally, a build with GRAPH_STORE_REFUSE_PRUNED_POI.

Everything (PostgreSQL cluster, IPFS repo, anvil, nodes) is created under
--work, which must not exist yet. Only the Python standard library is used.
See docs/poi-pruned-blocks.md.
"""
import argparse, json, os, secrets, shutil, subprocess, sys, time, urllib.request
from pathlib import Path

HERE = Path(__file__).resolve().parent
PG, IPFS, ANVIL = 25432, 25001, 25545
NAME = "test/poi-prune"
INDEXER = "0x" + "11" * 20
# prune: auto keeps 500 blocks and prunes once more than 500 * 1.2 are held.
# startBlock is 1, so head 601 is the first to prune, at 601 - 500 = 101.
BEFORE, HEAD, EARLIEST = 590, 601, 101

ap = argparse.ArgumentParser(description=__doc__)
ap.add_argument("--upstream", required=True, help="upstream graph-node binary")
ap.add_argument("--candidate", required=True, help="candidate graph-node binary")
ap.add_argument("--fixed", help="graph-node binary that has the opt-in guard")
ap.add_argument("--pg-bin", required=True, help="PostgreSQL bin directory")
ap.add_argument("--ipfs", default="ipfs")
ap.add_argument("--anvil", default="anvil")
ap.add_argument("--graph-cli", required=True, help="graph-cli, installed in this directory")
ap.add_argument("--work", required=True)
args = ap.parse_args()

work = Path(args.work).resolve()
work.mkdir(parents=True)
procs = {}
password = secrets.token_hex(16)  # for the throwaway cluster only


def run(*cmd, **kw):
    r = subprocess.run([str(c) for c in cmd], capture_output=True, text=True, **kw)
    if r.returncode:
        sys.exit(f"{cmd[0]} failed:\n{r.stdout}\n{r.stderr}")
    return r.stdout


def spawn(key, cmd, env=None):
    log = open(work / f"{key}.log", "w")
    procs[key] = subprocess.Popen([str(c) for c in cmd], stdout=log, stderr=log,
                                  env={**os.environ, **(env or {})})


def stop(key):
    p = procs.pop(key)
    p.terminate()
    try:
        p.wait(30)
    except subprocess.TimeoutExpired:
        p.kill()
        p.wait()


def post(url, body):
    req = urllib.request.Request(url, json.dumps(body).encode(), {"content-type": "application/json"})
    with urllib.request.urlopen(req, timeout=60) as r:
        return json.load(r)


def rpc(method, *params, url=f"http://127.0.0.1:{ANVIL}"):
    r = post(url, {"jsonrpc": "2.0", "id": 1, "method": method, "params": list(params)})
    if "error" in r:
        sys.exit(f"{method}: {r['error']}")
    return r["result"]


def wait(what, check, seconds=300):
    end = time.time() + seconds
    while time.time() < end:
        for key, p in procs.items():
            if p.poll() is not None:
                sys.exit(f"{key} exited, see {work / key}.log")
        try:
            if check():
                return
        except OSError:
            pass
        time.sleep(0.5)
    sys.exit(f"timed out waiting for {what}")


def psql(db, sql):
    return run(f"{args.pg_bin}/psql", "-h", "127.0.0.1", "-p", PG, "-U", "graph", "-d", db,
               "-v", "ON_ERROR_STOP=1", "-Atc", sql, env={**os.environ, "PGPASSWORD": password}).strip()


class Node:
    def __init__(self, key, binary, db, base, refuse=None):
        self.key, self.binary, self.db, self.base = key, binary, db, base
        self.env = {"GRAPH_LOG": "info", "GRAPH_STORE_REFUSE_PRUNED_POI": refuse or "false"}

    def __enter__(self):
        b = self.base
        spawn(self.key, [
            self.binary, "--postgres-url", f"postgresql://graph:{password}@127.0.0.1:{PG}/{self.db}",
            "--ethereum-rpc", f"test:http://127.0.0.1:{ANVIL}", "--ipfs", f"127.0.0.1:{IPFS}",
            "--http-port", b, "--admin-port", b + 1, "--index-node-port", b + 2,
            "--metrics-port", b + 3, "--graphman-port", b + 4,
        ], self.env)
        wait(f"{self.key} index-node", lambda: self.query("{ __typename }"), 180)
        return self

    def __exit__(self, *exc):
        if self.key in procs:
            stop(self.key)

    def raw(self, q):
        return post(f"http://127.0.0.1:{self.base + 2}/graphql", {"query": q})

    def query(self, q):
        r = self.raw(q)
        if "errors" in r:
            sys.exit(f"{self.key}: {r['errors']}")
        return r["data"]

    def deploy(self):
        admin = f"http://127.0.0.1:{self.base + 1}"
        post(admin, {"jsonrpc": "2.0", "id": 1, "method": "subgraph_create", "params": {"name": NAME}})
        out = run(args.graph_cli, "deploy", "--node", admin, "--ipfs", f"http://127.0.0.1:{IPFS}",
                  "--version-label", "v1", NAME, cwd=HERE)
        self.id = self.status()["subgraph"]
        return out

    def status(self):
        s = self.query(f'{{ indexingStatusesForSubgraphName(subgraphName: "{NAME}") {{ subgraph health '
                       'fatalError { message } chains { earliestBlock { number } latestBlock { number } } } }')
        s = s["indexingStatusesForSubgraphName"]
        if not s:
            return None
        if s[0]["fatalError"]:
            sys.exit(f"{self.key}: {s[0]['fatalError']}")
        return s[0]

    def block(self, which):
        s = self.status()
        b = s and s["chains"] and s["chains"][0][which]
        return int(b["number"]) if b else None

    def public(self, subgraph, blocks):
        """publicProofsOfIndexing for one request holding `blocks`"""
        reqs = ", ".join(f'{{deployment: "{subgraph}", blockNumber: {n}}}' for n in blocks)
        return self.raw(f"{{ publicProofsOfIndexing(requests: [{reqs}]) "
                        "{ block { number } proofOfIndexing } }")

    def sweep(self, subgraph, hashes):
        """Both APIs for every block in `hashes`: {block: (poi, publicPoi)}"""
        blocks = sorted(hashes)
        private, public = {}, {}
        for i in range(0, len(blocks), 10):
            chunk = blocks[i:i + 10]
            fields = " ".join(
                f'b{n}: proofOfIndexing(subgraph: "{subgraph}", blockNumber: {n}, '
                f'blockHash: "{hashes[n]}", indexer: "{INDEXER}")' for n in chunk)
            private.update({int(k[1:]): v for k, v in self.query(f"{{ {fields} }}").items()})
            r = self.public(subgraph, chunk)
            # One block without a POI fails the whole request, so ask one by one
            for one in [r] if "errors" not in r else [self.public(subgraph, [n]) for n in chunk]:
                if "errors" in one:
                    n = next(x for x in chunk if x not in public)
                    public[n] = "error: " + one["errors"][0]["message"]
                    continue
                public.update({int(x["block"]["number"]): x["proofOfIndexing"]
                               for x in one["data"]["publicProofsOfIndexing"]})
        return {n: (private[n], public[n]) for n in blocks}


def hashes_up_to(n):
    return {i: rpc("eth_getBlockByNumber", hex(i), False)["hash"] for i in range(n + 1)}


def pruned_rows(db):
    schema = psql(db, "select name from deployment_schemas")
    return sum(int(psql(db, f'select count(*) from {schema}."{t}" where upper(block_range) <= {EARLIEST}'))
               for t in ("poi2$", "counter"))


def rows(db):
    schema = psql(db, "select name from deployment_schemas")
    # rows that are visible at a retained block
    return [psql(db, f'select {cols}, block_range from {schema}."{t}" where upper_inf(block_range) '
                     f'or upper(block_range) > {EARLIEST} order by lower(block_range)')
            for t, cols in (("poi2$", "id, digest"), ("counter", "id, count, last_block"))]


checks = []


def check(name, ok, detail=""):
    checks.append({"check": name, "ok": bool(ok), "detail": detail})
    print(("PASS " if ok else "FAIL ") + name + (f" ({detail})" if detail else ""), flush=True)


def differing(a, b, blocks):
    return [n for n in blocks if a[n] != b[n]]


try:
    data = work / "pg"
    (work / "pw").write_text(password)
    run(f"{args.pg_bin}/initdb", "-D", data, "-U", "graph", "--pwfile", work / "pw", "--auth=scram-sha-256",
        "--locale=C", "--encoding=UTF8")
    spawn("postgres", [f"{args.pg_bin}/postgres", "-D", data, "-p", PG, "-h", "127.0.0.1", "-k", "",
                       "-c", "shared_preload_libraries=pg_stat_statements", "-c", "max_connections=300"])
    wait("postgres", lambda: subprocess.run([f"{args.pg_bin}/pg_isready", "-q", "-h", "127.0.0.1",
                                             "-p", str(PG)]).returncode == 0)
    for db in ("upstream", "candidate"):
        psql("postgres", f"create database {db}")
        for ext in ("pg_trgm", "btree_gist", "postgres_fdw", "pg_stat_statements"):
            psql(db, f"create extension {ext}")

    ipfs_env = {"IPFS_PATH": str(work / "ipfs")}
    for cmd in (["init"], ["config", "Addresses.API", f"/ip4/127.0.0.1/tcp/{IPFS}"],
                ["config", "Addresses.Gateway", f"/ip4/127.0.0.1/tcp/{IPFS + 1}"],
                ["config", "--json", "Addresses.Swarm", "[]"]):
        run(args.ipfs, *cmd, env={**os.environ, **ipfs_env})
    spawn("ipfs", [args.ipfs, "daemon", "--offline"], ipfs_env)
    spawn("anvil", [args.anvil, "--port", ANVIL, "--host", "127.0.0.1"])
    wait("anvil", lambda: rpc("eth_blockNumber"))
    wait("ipfs", lambda: subprocess.run([args.ipfs, "--api", f"/ip4/127.0.0.1/tcp/{IPFS}", "id"],
                                        capture_output=True, env={**os.environ, **ipfs_env}).returncode == 0)
    rpc("anvil_mine", hex(BEFORE))

    nodes = [Node("upstream", args.upstream, "upstream", 26000),
             Node("candidate", args.candidate, "candidate", 26100)]
    results, batches = {}, {}
    with nodes[0], nodes[1]:
        for n in nodes:
            n.deploy()
        dep = nodes[0].id
        check("same deployment id", nodes[1].id == dep, dep)
        for n in nodes:
            wait(f"{n.key} at {BEFORE}", lambda: n.block("latestBlock") == BEFORE)
        hashes = hashes_up_to(BEFORE)
        for n in nodes:
            check(f"{n.key} unpruned", n.block("earliestBlock") == 0)
            results[f"{n.key} before prune"] = n.sweep(dep, hashes)
            psql(n.db, "analyze")  # pruning picks tables from planner statistics

        rpc("anvil_mine", hex(HEAD - BEFORE))
        hashes = hashes_up_to(HEAD)
        for n in nodes:
            wait(f"{n.key} prune", lambda: n.block("latestBlock") == HEAD
                 and n.block("earliestBlock") == EARLIEST and pruned_rows(n.db) == 0)
            check(f"{n.key} pruned automatically", True, f"earliest {EARLIEST}, head {HEAD}")
            results[f"{n.key} after prune"] = n.sweep(dep, hashes)
        check("retained entity and POI rows identical", rows("upstream") == rows("candidate"))

    def reopen(key, binary, refuse=None):
        with Node(key, binary, "upstream", 26200, refuse) as n:
            wait(f"{key} at {HEAD}", lambda: n.block("latestBlock") == HEAD)
            results[key] = n.sweep(dep, hashes)
            r = n.public(dep, [EARLIEST - 1, EARLIEST])
            batches[key] = r["errors"][0]["message"] if "errors" in r else "answered"

    reopen("candidate on upstream db", args.candidate)
    if args.fixed:
        reopen("fixed flag off on upstream db", args.fixed)
        reopen("fixed flag on on upstream db", args.fixed, "true")
    reopen("upstream again", args.upstream)

    NULL_PUBLIC = "error: Null value resolved for non-null field `proofOfIndexing`"
    ref = results["upstream before prune"]
    up = results["upstream after prune"]
    retained = range(EARLIEST, HEAD + 1)
    below = range(0, EARLIEST)
    check("both APIs answer every block before pruning", all(v is not None and v.startswith("0x") for pair in ref.values() for v in pair))
    check("candidate == upstream before pruning", not differing(ref, results["candidate before prune"], ref))
    for key in results:
        if key.endswith("before prune") or key == "upstream after prune" or "flag on" in key:
            continue
        d = differing(up, results[key], up)
        check(f"{key} == upstream after pruning, blocks 0..{HEAD}", not d, f"{len(d)} differ")
    d = differing(ref, up, range(EARLIEST, BEFORE + 1))
    check(f"retained blocks {EARLIEST}..{BEFORE} keep their pre-prune POI", not d, f"{len(d)} differ")
    for i, api in enumerate(("proofOfIndexing", "publicProofsOfIndexing")):
        wrong = [n for n in below if up[n][i] and up[n][i].startswith("0x") and up[n][i] != ref[n][i]]
        check(f"upstream {api} answers pruned blocks with a different POI", wrong,
              f"{len(wrong)} of {len(below)} blocks")
    if args.fixed:
        on = results["fixed flag on on upstream db"]
        check(f"flag on: proofOfIndexing null below {EARLIEST}", all(on[n][0] is None for n in below))
        check(f"flag on: publicProofsOfIndexing errors below {EARLIEST}",
              all(on[n][1] == NULL_PUBLIC for n in below))
        mixed = batches["fixed flag on on upstream db"]
        check(f"flag on: one pruned block fails a batch that also asks for block {EARLIEST}",
              mixed == NULL_PUBLIC[7:], mixed)
        check(f"flag on: == upstream at {EARLIEST}..{HEAD}", not differing(up, on, retained))

    samples = [0, EARLIEST - 2, EARLIEST - 1, EARLIEST, EARLIEST + 1, BEFORE, HEAD]
    (work / "results.json").write_text(json.dumps({
        "deployment": dep, "earliest": EARLIEST, "head": HEAD, "checks": checks,
        "mixed_batch": batches,
        "samples": {k: {n: v[n] for n in samples if n in v} for k, v in results.items()},
    }, indent=1))
finally:
    for key in list(procs)[::-1]:
        stop(key)
    shutil.rmtree(work / "pg", ignore_errors=True)
    (work / "pw").unlink(missing_ok=True)

sys.exit(0 if all(c["ok"] for c in checks) else 1)
