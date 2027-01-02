"""Read-only node profiler and proof-gated scratch comparison."""
import argparse
import hashlib
import json
import base64
import hmac
import os
from pathlib import Path
import re
import secrets
import shutil
import statistics
import subprocess as sp
import sys
import tempfile
import time
import urllib.error
import urllib.request

import yaml

QUICK = Path(__file__).with_name("quickstart.sh").resolve()
RPC = "https://gateway.tenderly.co/public/mainnet"
START, END = 6175295, 6179190
CID = "QmZt322er3sAga3mqrdSodppQLspHuqytwQBYvENt2Jd8H"
BASE = "Qmbsc6XQWbiv4DfLVfaNciScqYLyDWUYjWzrFBbzzmRsMB"
BASE_POI = "0xfa2aa85b59c8fecdd6b4873512ab44582b069b7093f23b987a9869c4b58c99a0"
INGESTOR = "GRAPH_ETHEREUM_BLOCK_INGESTOR_MAX_CONCURRENT_JSON_RPC_CALLS_FOR_TXN_RECEIPTS"
RELEASE = "ff74de99bc41725fb730f2f33648f93e048569b29e65012c2563058c2ff34389"
STOCK = "218bb0e23ba00e2ec51b8c5161d944da9768d763b65f91fc2901c4ae22581eaa"


def write(path, value):
    path.write_text(json.dumps(value, indent=2, sort_keys=True) + "\n")


# Linux exposes AVX flags only when the kernel supports the extended state.
V2 = set("lm sse sse2 fxsr cx16 lahf_lm popcnt pni ssse3 sse4_1 sse4_2".split())
V3 = V2 | set("avx avx2 bmi1 bmi2 f16c fma abm movbe xsave".split())
V4 = V3 | set("avx512f avx512bw avx512cd avx512dq avx512vl".split())
ZEN4 = V4 | set("""
    adx aes avx512_bf16 avx512_bitalg avx512ifma avx512vbmi avx512_vbmi2
    avx512_vnni avx512_vpopcntdq gfni pclmulqdq rdrand rdseed sha_ni sse4a
    vaes vpclmulqdq xsavec xsaveopt xsaves
""".split())


def is_zen4(cpu):
    if cpu.get("vendor_id") != "AuthenticAMD" or cpu.get("cpu family") != "25":
        return False
    try:
        model = int(cpu.get("model", ""))
    except ValueError:
        return False
    return 0x10 <= model <= 0x1f or 0x60 <= model <= 0x7f or 0xa0 <= model <= 0xaf


def cpu_info():
    try:
        raw = Path("/proc/cpuinfo").read_text()
    except (OSError, UnicodeError):
        raw = ""
    records = []
    for section in re.split(r"\n\s*\n", raw.strip()):
        fields = {}
        for line in section.splitlines():
            key, sep, value = line.partition(":")
            if sep:
                fields[key.strip()] = value.strip()
        if "processor" in fields:
            records.append(fields)
    model = records[0].get("model name") if records else None
    cores = None
    if records and all(c.get("physical id", "").isdigit() and c.get("core id", "").isdigit()
                       for c in records):
        cores = len({(c["physical id"], c["core id"]) for c in records})
    if not model or not cores:
        try:
            output = sp.check_output(["lscpu", "-J"], text=True, stderr=sp.DEVNULL,
                                     env={**os.environ, "LC_ALL": "C"})
            data = {row["field"].rstrip(":"): row["data"] for row in json.loads(output)["lscpu"]}
            model = model or data.get("Model name")
            count = int(data["Socket(s)"]) * int(data["Core(s) per socket"])
            if count > 0:
                cores = cores or count
        except (OSError, sp.SubprocessError, ValueError, TypeError, KeyError, AttributeError):
            pass

    # lscpu's summary alone cannot establish support on every processor.
    flags = None
    for c in records:
        features = set(c.get("flags", "").split())
        if "lzcnt" in features:
            features.add("abm")
        flags = features if flags is None else flags & features
    flags = flags or set()
    isa = ("x86-64-v4" if V4 <= flags else "x86-64-v3" if V3 <= flags else
           "x86-64-v2" if V2 <= flags else "generic")
    zen4 = bool(records) and all(map(is_zen4, records))
    build = "znver4" if zen4 and ZEN4 <= flags else "x86-64-v3" if V3 <= flags else "generic"
    return dict(model=model or "unknown", physical_cores=cores, isa=isa,
                architecture="Zen 4" if zen4 else "unknown", release_build=build)


def host(vm):
    ram = int(Path("/proc/meminfo").read_text().split()[1]) // 1024
    threads = len(os.sched_getaffinity(0))
    memory = ram
    quota = cap = None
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
                        cores = int(n) / int(period[0])
                        quota = cores if quota is None else min(quota, cores)
                        threads = min(threads, max(1, int(cores)))
                    else:
                        cap = int(n) if cap is None else min(cap, int(n))
                        memory = min(memory, cap // 1048576)
    disks = json.loads(sp.check_output(["lsblk", "-Jdn", "-o", "NAME,TYPE,TRAN,ROTA"]))
    devices = [d for d in disks["blockdevices"] if d["type"] == "disk"]
    nvme = bool(devices) and all(d["tran"] == "nvme" and not d["rota"] for d in devices)
    if vm and (quota is None or quota > 4 or cap is None or cap > 8 * 1024**3):
        raise RuntimeError("run --vm in a 400% CPU, 8 GiB systemd scope")
    return dict(**cpu_info(),
                logical=os.cpu_count(), ram_mb=ram, disks=devices,
                threads=threads,
                memory_mb=memory,
                nvme=nvme, vm_profile=vm, cpu_quota=quota, memory_max_bytes=cap)


def request(url, data=None, quota=None):
    req = urllib.request.Request(url, None if data is None else json.dumps(data).encode(),
                                 {"Content-Type": "application/json"})
    with urllib.request.urlopen(req, timeout=15) as response:
        if quota is not None:
            read_quota(response.headers, quota)
        return response.read()


def read_quota(headers, quota):
    for name, value in headers.items():
        key = name.lower().removeprefix("x-").replace("rate-limit", "ratelimit")
        if key in ("ratelimit-limit", "ratelimit-remaining", "ratelimit-reset", "retry-after"):
            if re.fullmatch(r"[0-9]{1,12}", value):
                quota[key] = int(value)


def probe(url):
    samples, quota = [], {}
    if not url:
        return dict(status="unavailable", quota="unknown", samples=0, latency_ms=None)
    status = "ok"
    for i in range(2):
        t = time.monotonic()
        try:
            result = json.loads(request(url, dict(jsonrpc="2.0", id=i, method="eth_chainId", params=[]), quota))
            if not result.get("result"):
                status = "rpc error"
                break
        except urllib.error.HTTPError as e:
            read_quota(e.headers or {}, quota)
            status = str(e.code)
            break
        except (OSError, ValueError):
            status = "unavailable"
            break
        samples.append(round(1000 * (time.monotonic() - t)))
        if quota.get("ratelimit-remaining") == 0:
            status = "quota exhausted"
            break
        if not i:
            time.sleep(.25)
    return dict(status=status, latency_ms=statistics.median(samples) if samples else None,
                samples=len(samples), quota=quota or "unknown", load=os.getloadavg())


def config(root):
    return json.loads((root / ".quickstart/config.json").read_text())


def port(root, default):
    return default + 1000 if (root / ".tune-scratch").exists() else default


def sql(root, query):
    if root is None:
        env = {k: v for k, v in os.environ.items() if k.startswith("PG") or k in ("PATH", "HOME")}
        env["PGOPTIONS"] = "-c default_transaction_read_only=on -c statement_timeout=5000"
        return sp.check_output(["psql", "-XAtw", "-c", query], env=env, text=True,
                               timeout=15, stderr=sp.DEVNULL).strip()
    c = config(root)
    env = dict(PATH=os.environ["PATH"], PGPASSWORD=c["password"],
               PGOPTIONS="-c default_transaction_read_only=on -c statement_timeout=5000")
    return sp.check_output([Path(c["pgbin"]) / "psql", "-XAtw", "-h", "127.0.0.1",
                            "-p", str(port(root, 55441)), "-U", "graph", "-d", "graph", "-c", query],
                           env=env, text=True, stderr=sp.DEVNULL).strip()


def writes(root):
    return json.loads(sql(root, """
        select coalesce(json_object_agg(schemaname,n),'{}') from
        (select schemaname,sum(n_tup_ins+n_tup_upd+n_tup_del) n
         from pg_stat_user_tables group by schemaname) t"""))


def scan(root, vm=False, rpc=None, binary=None):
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
    latency = probe(rpc if root is None else rpc or config(root)["rpc"])
    declared = os.getenv("TUNE_RPC_MAX_BLOCK_RANGE")
    if declared:
        if not re.fullmatch(r"[1-9][0-9]{0,8}", declared):
            raise RuntimeError("TUNE_RPC_MAX_BLOCK_RANGE must be a positive integer")
        latency["max_block_range"] = int(declared)
    time.sleep(1)
    after = writes(root)
    elapsed = time.monotonic() - start
    try:
        endpoint = os.getenv("TUNE_METRICS_URL") if root is None else f"http://127.0.0.1:{port(root, 45440)}/metrics"
        metrics = request(endpoint).decode() if endpoint else ""
    except OSError:
        metrics = ""
    for row in rows:
        manifest = yaml.safe_load(row.pop("raw_yaml") or "") or {}
        sources = manifest.get("dataSources", []) + manifest.get("templates", [])
        row["handlers"] = {k: sum(len(s.get("mapping", {}).get(k, [])) for s in sources)
                           for k in ("blockHandlers", "callHandlers", "eventHandlers")}
        row["files"] = sum(s["kind"].startswith("file/") for s in sources)
        row["ipfs_sources"] = sum(s["kind"] == "file/ipfs" for s in sources)
        row["ipfs_links"] = len(set(re.findall(r"/ipfs/([a-zA-Z0-9]+)", str(manifest))))
        name = row.pop("name")
        row["writes_per_second"] = round((after.get(name, 0) - before.get(name, 0)) / elapsed, 2)

        def count(metric):
            return sum(float(line.split()[-1]) for line in metrics.splitlines()
                       if line.startswith("deployment_" + metric + "_execution_time_count{")
                       and row["subgraph"] in line)

        calls, other = count("eth_call"), count("host_fn")
        linked = sum(float(line.split()[-1]) for line in metrics.splitlines()
                     if line.startswith("deployment_host_fn_execution_time_count{")
                     and row["subgraph"] in line and 'host_fn_name="ethereum_call"' in line)
        if linked:
            row.update(eth_call_share=linked / other, share_source="estimated from host function counts")
        elif calls:
            row.update(eth_call_share=calls / (calls + other), share_source="estimated from call and host histograms")
        else:
            row.update(eth_call_share=None, share_source="unavailable")
        row["manifest_available"] = bool(manifest)
    if binary is None and root is not None:
        binary = root / "graph-node"
    code = binary.read_bytes() if binary else b""
    return dict(host=host(vm), postgres=settings, rpc=latency, deployments=rows,
                native_marker=b"GRAPH_NATIVE_HANDLERS" in code and BASE.encode() in code)


def advise(adviser, cpu, ram):
    task = dict(task="Return only JSON with polling_ms equal to 10000 or 15000 for uncertain RPC.",
                threads=cpu, memory_mb=ram)
    if adviser == "ollama":
        # The local model endpoint never receives endpoints, credentials or manifests.
        response = request("http://127.0.0.1:11434/api/generate", dict(
            model=os.environ.get("TUNE_MODEL", ""), stream=False, format="json",
            prompt=json.dumps(task)))
        reply = json.loads(response)
        if not isinstance(reply, dict) or not isinstance(reply.get("response"), str):
            return None
        raw = reply["response"]
    else:
        raw = sp.check_output([adviser], input=json.dumps(task), text=True, timeout=30,
                              env={"PATH": os.environ["PATH"], "HOME": str(Path.home())},
                              stderr=sp.DEVNULL)
    answer = json.loads(raw)
    if isinstance(answer, dict) and set(answer) == {"polling_ms"}:
        value = answer["polling_ms"]
        if type(value) is int and value in (10000, 15000):
            return value


def recommended_build(host, cpu_specific=False):
    """Generic unless the operator opts in to the build detected for this CPU."""
    return host.get("release_build", "generic") if cpu_specific else "generic"


def decide(profile, adviser=None, cpu_specific=False):
    h, pg, rpc = (profile[k] for k in ("host", "postgres", "rpc"))
    ram, cpu = h["memory_mb"], h["threads"]
    workers = min(cpu, h.get("physical_cores") or cpu)
    build = recommended_build(h, cpu_specific)
    max_conn = int(pg["max_connections"])
    if ram < 1024 or max_conn < 20:
        raise ValueError("insufficient headroom")
    slow = rpc["status"] != "ok" or rpc["latency_ms"] > 500
    heavy = any(d["handlers"]["callHandlers"] or d["handlers"]["blockHandlers"]
                or (d["eth_call_share"] or 0) > .25 for d in profile["deployments"])
    interval = 10000 if slow else 5000
    reason = f"RPC {rpc['status']}, median {rpc['latency_ms']} ms"
    if adviser and rpc["status"] in ("unavailable", "rpc error"):
        try:
            choice = advise(adviser, cpu, ram)
            if choice is not None:
                interval = choice
                reason += ", bounded local adviser choice"
        except (ValueError, OSError, sp.SubprocessError):
            reason += ", adviser failed so retain conservative default"
    fast = not heavy and not slow and h["nvme"] and not h.get("vm_profile")
    # Providers cap eth_getLogs ranges, so exceed 1000 only on a declared limit.
    limit = rpc.get("max_block_range")
    blocks = 500 if heavy or slow else (2000 if fast and limit and limit >= 2000 else 1000)
    if limit:
        blocks = min(blocks, limit)
    env = {"STORE_CONNECTION_POOL_SIZE": min(max_conn // 4, max(5, workers * 2), 32),
           "GRAPH_QUERY_CACHE_MAX_MEM": min(1024, ram // 32),
           "ETHEREUM_POLLING_INTERVAL": interval,
           "GRAPH_ETHEREUM_MAX_BLOCK_RANGE_SIZE": blocks,
           INGESTOR: min(64, cpu * (2 if slow else 4)),
           "GRAPH_ENTITY_CACHE_SIZE": min(256000, ram * 16),
           "GRAPH_STORE_WRITE_BATCH_MEMOIZE": "true"}
    if h.get("physical_cores"):
        env["TOKIO_WORKER_THREADS"] = workers
    native = profile["native_marker"] and bool(profile["deployments"]) and all(
        d.get("subgraph") == BASE for d in profile["deployments"])
    if native:
        env["GRAPH_NATIVE_HANDLERS"] = BASE
    postgres = {"shared_buffers": f"{min(8192, ram // 4)}MB",
                "work_mem": f"{max(1, min(32, ram // (8 * max_conn)))}MB",
                "effective_io_concurrency": 200 if h["nvme"] and not h.get("vm_profile") else 16}
    reasons = [
        f"Download the {build} release for this host ({h.get('isa', 'unknown')}).",
        f"Size the pool at two connections per worker ({workers} workers), minimum five, "
        f"capped at 32 and a quarter of {max_conn} connections.",
        f"Reserve 1/32 of {ram} MiB for query cache (up to 1024), 1/4 for shared buffers (up to 8192).",
        f"Budget work memory across {max_conn} connections and eight operations per connection.",
        f"Use {'NVMe' if postgres['effective_io_concurrency'] == 200 else 'conservative disk'} concurrency from transport and profile.",
        f"Poll every {interval} ms given {reason}.",
        f"Use {env['GRAPH_ETHEREUM_MAX_BLOCK_RANGE_SIZE']} blocks per range. Slow RPC or heavy handlers reduce it. Light NVMe workloads double it only with a declared RPC limit of 2000 or more (heavy={heavy}, fast={fast}, declared limit={limit or 'none'}).",
        f"Allow {env[INGESTOR]} concurrent receipt requests, four per thread or two on slow RPC, capped at 64.",
        f"Budget 16 KB per MiB of RAM for entity caching, capped at 256000 KB for {ram} MiB.",
        "Keep built-in Wasm paths and default write memoization to reuse repeated store operations.",
        "Enable only the audited Base mapping identified in the binary and store." if native else
        f"Leave native handlers unset. Require both binary markers (found={profile['native_marker']}) and exclusively the audited Base deployment."]
    return dict(env=env, postgres=postgres, reasons=reasons, release_build=build)


def gate(runs, end=END, expected=None):
    ref = runs["stock"]
    return bool(re.fullmatch("0x[0-9a-f]{64}", ref["poi"] or "")
                and re.fullmatch("0x[0-9a-f]{64}", ref["hash"] or "")
                and (expected is None or ref["poi"] == expected)
                and all(runs[k]["end"] == end and runs[k]["hash"] == ref["hash"]
                        and runs[k]["poi"] == ref["poi"] for k in ("stock", "baseline", "tuned")))


def redact(line, secrets_seen):
    for value in secrets_seen:
        if value:
            line = line.replace(value, "[redacted]")
    line = re.sub(r"[A-Za-z][A-Za-z0-9+.-]*://[^\s\"',)]+", "[url]", line)
    line = re.sub(r"(?i)(authorization|bearer|password|token|secret|api[_-]?key)(\W+)(bearer\s+)?[^\s\"',)]+",
                  r"\1\2[redacted]", line)
    line = re.sub(r"[A-Za-z0-9_-]{32,}", "[long value]", line)
    return "".join(c for c in line if c.isprintable())[:240]


def diagnose(root, stderr):
    """Short redacted cause: the last quickstart error and the last node warning."""
    try:
        c = config(root)
    except (OSError, ValueError):
        c = {}
    hidden = (c.get("password"), c.get("rpc"))
    errors = [x for x in stderr.splitlines() if x.startswith("Error: ")]
    try:
        with (root / ".quickstart/node.log").open("rb") as log:
            log.seek(max(0, log.seek(0, os.SEEK_END) - 65536))
            tail = log.read().decode(errors="replace").splitlines()
    except OSError:
        tail = []
    warnings = [x for x in tail if re.search(r"\b(ERRO|WARN|CRIT)\b", x)]
    return "; ".join(redact(x, hidden) for x in errors[-1:] + warnings[-1:])


def quick(root, action, **extra):
    env = {k: v for k, v in os.environ.items() if k in ("PATH", "HOME", "LANG", "LD_LIBRARY_PATH")}
    # A file, not a pipe: background services must not be able to hold it open.
    with tempfile.TemporaryFile() as errors:
        try:
            sp.run(["bash", QUICK, action], cwd=root, env={**env, **extra}, check=True,
                   stdout=sp.DEVNULL, stderr=errors, timeout=300)
        except (sp.CalledProcessError, sp.TimeoutExpired) as error:
            errors.seek(0)
            cause = diagnose(root, errors.read().decode(errors="replace"))
            kind = "timed out" if isinstance(error, sp.TimeoutExpired) else "failed"
            raise RuntimeError(f"quickstart {action} {kind}" + (f": {cause}" if cause else "")) from None


def check_load():
    load = os.getloadavg()
    state = Path.home() / "orchestra/state"
    flags = {}
    token = os.getenv("BENCH_EXCLUSIVE_TOKEN", "").encode()
    for name in ("bench-exclusive", "codspeed-bench/bench-exclusive"):
        try:
            owner = (state / name).read_bytes()
        except FileNotFoundError:
            flags[name] = "absent"
            continue
        # The host helper writes token=, pid= and started= lines.
        tokens = [line[6:] for line in owner.splitlines() if line.startswith(b"token=")]
        if not token or len(tokens) != 1 or not hmac.compare_digest(token, tokens[0]):
            raise RuntimeError("another benchmark owns the host")
        flags[name] = "owned"
    if load[0] > .8 * os.cpu_count():
        raise RuntimeError("benchmark host busy")
    return dict(average=load, exclusive=flags)


def digest(binary):
    return hashlib.sha256(binary.read_bytes()).hexdigest()


def head(root):
    return sql(root, "select block_number||':'||encode(block_hash,'hex')||':'||entity_count from subgraphs.head")


def unixfs_cid(data):
    """Kubo CIDv0 for a single UnixFS file chunk, as in the Base fixture."""
    if len(data) > 262144:
        raise ValueError("multi-chunk fixture")

    def varint(n):
        return bytes([n]) if n < 128 else bytes([128 | (n & 127)]) + varint(n >> 7)

    file = b"\x08\x02\x12" + varint(len(data)) + data + b"\x18" + varint(len(data))
    node = b"\x0a" + varint(len(file)) + file
    n = int.from_bytes(b"\x12\x20" + hashlib.sha256(node).digest(), "big")
    cid = ""
    while n:
        n, index = divmod(n, 58)
        cid = "123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz"[index] + cid
    return cid


def base_fixture(directory):
    manifest = (directory / BASE).read_text()
    files = {}
    for cid in {BASE, *re.findall(r"/ipfs/(Qm\w{44})", manifest)}:
        data = (directory / cid).read_bytes()
        if unixfs_cid(data) != cid:
            raise RuntimeError("fixture CID mismatch")
        files[cid] = data
    # The field proof is for the derived, pre-graft manifest. Never serve
    # changed bytes under the audited deployment's CID.
    derived = re.sub(r"(?m)^graft:\n(?:  .*\n)+", "", manifest)
    derived = derived.replace("  - grafting\n", "").encode()
    deployment = unixfs_cid(derived)
    files[deployment] = derived
    return deployment, dict(files={k: base64.b64encode(v).decode() for k, v in files.items()},
                            sha256={k: hashlib.sha256(v).hexdigest() for k, v in files.items()})


def window(root):
    path = root / ".quickstart/tune-window.json"
    return json.loads(path.read_text()) if path.exists() else dict(deployment=CID, end=END)


def proof(root, pinned=None):
    if pinned:
        number, block, entities = pinned["end"], pinned["hash"][2:], pinned["entities"]
    else:
        number, block, entities = head(root).split(":")
    target = window(root)
    if (root / ".tune-scratch").exists() and int(number) != target["end"]:
        raise RuntimeError("unexpected head")
    query = f'{{proofOfIndexing(subgraph:"{target["deployment"]}",blockNumber:{number},blockHash:"0x{block}")}}'
    result = json.loads(request(f"http://127.0.0.1:{port(root, 45430)}/graphql", {"query": query}))
    return dict(end=int(number), hash="0x" + block, entities=int(entities),
                poi=result["data"]["proofOfIndexing"])


def snapshot(root, pinned=None):
    if window(root)["deployment"] != CID:
        return proof(root)
    block = proof(root, pinned)
    data = json.loads(request(f"http://127.0.0.1:{port(root, 45400)}/subgraphs/name/quickstart", {
        "query": "{ gravatars(first:1000, orderBy:id, block:{number:%d}) { id owner displayName imageUrl } }" % block["end"]}))
    if data.get("errors") or not data["data"]["gravatars"]:
        raise RuntimeError("empty snapshot")
    return dict(**block, result_sha256=hashlib.sha256(
        json.dumps(data["data"], sort_keys=True).encode()).hexdigest())


def pg_settings(root):
    return json.loads(sql(root, """
        select json_object_agg(name,setting) from pg_settings
        where name in ('shared_buffers','work_mem','effective_io_concurrency')"""))


def apply(root, trial):
    # Recreate settings from rules, never execute a user-edited env file.
    receipt = json.loads((trial / "receipt.json").read_text())
    profile = json.loads((trial / "profile.json").read_text())
    env = decide(profile)["env"]
    if (receipt.get("deployment") != CID or not receipt.get("accepted")
            or not gate(receipt["runs"]) or digest(root / "graph-node") != RELEASE
            or [d["subgraph"] for d in profile["deployments"]] != [CID]
            or (trial / "verified.env").read_text() != env_text(env)):
        raise RuntimeError("require a verified matching Gravatar trial and release")
    c = config(root)
    if "tune_env" in c or (root / ".tune-scratch").exists():
        raise RuntimeError("expected an untuned quickstart")
    before = snapshot(root)
    if not (root / "graph-node.stock").exists():
        quick(root, "prepare-rollback")
    if digest(root / "graph-node.stock") != STOCK:
        raise RuntimeError("stock digest mismatch")
    c["tune_env"] = {k: str(v) for k, v in env.items()}
    write(root / ".quickstart/config.json", c)
    try:
        quick(root, "tune-restart")
        after = snapshot(root, before)
        if before != after or not after["poi"]:
            raise RuntimeError("apply verification failed")
    except Exception:
        c = config(root)
        c.pop("tune_env", None)
        write(root / ".quickstart/config.json", c)
        quick(root, "tune-restart")
        raise
    return dict(before=before, after=after)


def env_text(env):
    return "".join(f"{k}={v}\n" for k, v in env.items())


def rollback(root):
    original = config(root).get("tune_pg")
    before = snapshot(root)
    if not (root / "graph-node.stock").exists():
        quick(root, "prepare-rollback")
    timed = (root / ".tune-scratch").exists()
    load = check_load() if timed else None
    start = time.monotonic()
    quick(root, "rollback")
    seconds = time.monotonic() - start
    after = snapshot(root, None if timed else before)
    restored = pg_settings(root)
    if original and original != restored:
        raise RuntimeError("Postgres rollback verification failed")
    if before != after or not after["poi"] or digest(root / "graph-node") != STOCK:
        raise RuntimeError("rollback verification failed")
    result = dict(before=before, after=after, postgres=restored)
    if timed:
        result.update(seconds=seconds, load=load, final_load=check_load())
    return result


def tune_pg(root, settings):
    state = root / ".quickstart"
    c = config(root)
    c["tune_pg"] = pg_settings(root)
    write(state / "config.json", c)
    with (state / "pg/postgresql.conf").open("a") as out:
        out.write("\ninclude = 'tune.conf'\n")
    (state / "pg/tune.conf").write_text("".join(f"{k} = {v}\n" for k, v in settings.items()))
    sp.run([Path(c["pgbin"]) / "pg_ctl", "-D", state / "pg", "-l", state / "postgres.log",
            "-m", "fast", "-w", "restart"], check=True, stdout=sp.DEVNULL,
           env={"PATH": os.environ["PATH"]}, timeout=90)
    actual = pg_settings(root)
    expected = dict(shared_buffers=str(int(settings["shared_buffers"][:-2]) * 128),
                    work_mem=str(int(settings["work_mem"][:-2]) * 1024),
                    effective_io_concurrency=str(settings["effective_io_concurrency"]))
    if actual != expected:
        raise RuntimeError("scratch Postgres did not apply plan")


def replay(root, binary, stock, url, plan, target, fixture):
    env = plan["env"] if plan else {}
    root.mkdir(mode=0o700)
    state = root / ".quickstart"
    state.mkdir()
    write(state / "config.json", dict(password=secrets.token_hex(16), rpc=url,
                                      tune_network="base" if fixture else "mainnet"))
    if fixture:
        write(state / "tune-window.json", target)
        write(state / "fixture.json", fixture)
    (root / ".tune-scratch").touch()
    shutil.copy(binary, root / "graph-node")
    shutil.copy(stock, root / "graph-node.stock")
    if env:
        c = config(root)
        c["tune_env"] = {k: str(v) for k, v in env.items()}
        write(state / "config.json", c)
    quick(root, "postgres")
    if plan:
        tune_pg(root, plan["postgres"])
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
    return dict(seconds=elapsed, blocks_s=(target["end"] - target["start"] + 1) / elapsed, peak_kib=rss,
                wal_bytes=wal, postgres=pg_settings(root), load=load, final_load=check_load(), **proof(root))


def proxy(rpc, end):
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
                        answer = dict(jsonrpc="2.0", id=item["id"], result=hex(end))
                    else:
                        if item["method"] == "eth_getBlockByNumber" and item["params"][0] == "latest":
                            item["params"][0] = hex(end)
                        answer = json.loads(request(rpc, item))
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
    load = check_load()
    limits = host(args.vm)
    rpc = os.getenv("TUNE_RPC_URL", RPC)
    target = dict(start=START, end=END, deployment=CID, expected=None)
    fixture = None
    if args.base_fixture:
        deployment, fixture = base_fixture(args.base_fixture)
        target = dict(start=25350988, end=25352987, deployment=deployment,
                      source=BASE, expected=BASE_POI)
        rpc = os.environ["TUNE_RPC_URL"]
    out = args.output.resolve()
    out.mkdir(mode=0o700)
    server = proxy(rpc, target["end"])
    url = f"http://127.0.0.1:{server.server_port}"
    receipt = dict(**target, runs={}, bench_exclusive=load["exclusive"], accepted=False,
                   host=limits, io_priority=sp.check_output(["ionice"], text=True).strip())
    plan = None
    try:
        for name in ("baseline", "stock", "tuned"):
            if not args.json:
                print(name, flush=True)
            root = out / name
            try:
                receipt["runs"][name] = replay(root, stock if name == "stock" else binary,
                                               stock, url, plan if name == "tuned" else None, target, fixture)
                write(out / "receipt.json", receipt)
                if name == "baseline":
                    if server.limited:
                        raise RuntimeError("rate limited")
                    profile = scan(root, args.vm, rpc)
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
                    receipt["accepted"] = gate(receipt["runs"], target["end"], target["expected"])
                    receipt["rollback"] = rollback(root)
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
    (out / "verified.env").write_text(env_text(plan["env"]))

    return receipt


def human(args):
    return sys.stdout.isatty() and not args.json and not os.getenv("CI")


def render(action, result):
    def paint(text, style):
        if "NO_COLOR" in os.environ or not sys.stdout.isatty():
            return str(text)
        return f"\033[{style}m{text}\033[0m"

    def grey(text):
        return paint(text, "38;2;136;136;153")

    def accent(text):
        return paint(text, "1;38;2;244;42;74")

    def white(text):
        return paint(text, "1;38;2;255;255;255")

    target = result.get("deployment", "local")
    print(grey(f"BLOODRUST // {action.upper()} // {target}"))
    if action == "bench":
        best = max(run["blocks_s"] for run in result["runs"].values())
        for name, run in result["runs"].items():
            speed = run["blocks_s"]
            stat = accent if speed == best else white
            print(stat(f"{speed:9.2f} BLOCKS/S") + grey(f" // {name.upper()}"))
            print(accent("█" * round(30 * speed / best)))
            print(grey(f"{run['seconds']:.3f} s // {run['peak_kib']} KiB peak // {run['wal_bytes']} WAL bytes"))
        print(white(result["runs"]["stock"]["poi"]))
    elif action == "decide":
        for section in ("env", "postgres"):
            print(accent(section.upper()))
            for key, value in result[section].items():
                print(grey(key + " = ") + white(value))
        for reason in result["reasons"]:
            print(reason)
    elif action == "scan":
        host = result["host"]
        print(accent(f"{host['threads']} THREADS // {host['memory_mb']} MiB"))
        print(white(host["model"]))
        print(grey(f"{host['physical_cores'] or 'unknown'} physical cores // {host['isa']}"))
        print(white(f"Download the {result['release_build']} release for this host."))
        for key in ("postgres", "rpc", "deployments"):
            print(accent(key.upper()))
            print(json.dumps(result[key], indent=2))
    else:
        print(white(result["after"]["poi"]))
        print(grey("STOCK // POSTGRES RESTORED" if action == "rollback" else "QUICKSTART // ENV APPLIED"))
    badge = "MATCH" if action in ("bench", "rollback") else "DONE"
    print(paint(f"[ {badge} ]", "1;48;2;244;42;74;38;2;255;255;255"))


def main():
    parser = argparse.ArgumentParser(prog="tune.sh", description=__doc__)
    commands = parser.add_subparsers(dest="action", required=True)
    for name in ("scan", "decide", "bench", "apply", "rollback"):
        sub = commands.add_parser(name)
        sub.add_argument("--json", action="store_true", help="emit only JSON")
        if name == "apply":
            sub.add_argument("trial", type=Path)
        if name == "scan":
            sub.add_argument("--external", action="store_true", help="use libpq PG variables and TUNE_METRICS_URL")
            sub.add_argument("--binary", type=Path)
        if name in ("scan", "decide"):
            sub.add_argument("--cpu-specific", action="store_true",
                             help="recommend the CPU-specific release detected for this host, not generic")
        if name in ("scan", "bench"):
            sub.add_argument("--vm", action="store_true")
        if name in ("decide", "bench"):
            sub.add_argument("--adviser", default=os.getenv("TUNE_ADVISER"), help="trusted local model executable")
        if name == "decide":
            sub.add_argument("profile", type=Path)
        if name == "bench":
            sub.add_argument("--base-fixture", type=Path, help="directory of CID-named Base IPFS files")
            for key in ("binary", "stock", "output"):
                sub.add_argument("--" + key, type=Path, required=True)
    args = parser.parse_args()
    os.umask(0o077)
    if getattr(args, "vm", False) and not os.getenv("TUNE_IN_SCOPE"):
        os.environ["TUNE_IN_SCOPE"] = "1"
        os.execvp("systemd-run", ["systemd-run", "--user", "--scope", "-p", "CPUQuota=400%",
                                 "-p", "MemoryMax=8G", "ionice", "-c", "3",
                                 sys.executable, *sys.argv])
    if args.action == "bench":
        result = bench(args)
    elif args.action == "apply":
        result = apply(Path.cwd(), args.trial)
    elif args.action == "decide":
        result = decide(json.loads(args.profile.read_text()), args.adviser, args.cpu_specific)
    elif args.action == "scan":
        result = scan(None if args.external else Path.cwd(), args.vm, os.getenv("TUNE_RPC_URL"), args.binary)
        result["release_build"] = recommended_build(result["host"], args.cpu_specific)
    else:
        result = rollback(Path.cwd())
    if human(args):
        render(args.action, result)
    elif args.action != "bench" or args.json:
        print(json.dumps(result, indent=2))


if __name__ == "__main__":
    try:
        main()
    except Exception as error:
        reason = str(error) if type(error) is RuntimeError else type(error).__name__
        sys.exit(f"Tune failed ({reason}). Check scratch state and dependencies.")
