# Tune a self-hosted Bloodrust node

Run on Linux with Python 3.10+, PyYAML, lsblk and the [quickstart](quickstart-self-host.md)
prerequisites. Put PostgreSQL server and client tools on PATH. Use a disposable
working directory. The scanner expects the running quickstart and its single
local primary store on 127.0.0.1 port 55441. Stop that demo before benchmarking.
The benchmark needs all quickstart ports free.

```bash
repo=/path/to/graph-node
bash "$repo/scripts/quickstart.sh" start
"$repo/scripts/tune.sh" scan > profile.json
"$repo/scripts/tune.sh" decide profile.json > plan.json
bash "$repo/scripts/quickstart.sh" prepare-rollback
bash "$repo/scripts/quickstart.sh" stop
"$repo/scripts/tune.sh" bench --binary ./graph-node --stock ./graph-node.stock --output trial
"$repo/scripts/tune.sh" bench --binary ./graph-node --stock ./graph-node.stock --output vm --vm
```

## Read the plan

The scanner uses read-only SQL with a statement timeout. It reads stored YAML,
counts handlers in sources and templates, and samples schema row mutations from
PostgreSQL statistics. Writes include internal rows and statistics can lag.
Missing manifests and unavailable metrics are marked. The host histogram share
is eth_call samples divided by eth_call plus other host function samples.
For the isolated Gravatar benchmark the proxy instead counts eth_call as a
fraction of all RPC requests, including ingestion. Two eth_chainId probes
estimate latency. HTTP 429 ends probing immediately. This cannot establish
a provider quota.

The plan explains each setting. PostgreSQL values are suggestions only.
Review memory across concurrent operations and other services. A binary
string match is only a capability hint. Native handlers stay off even with
a match, because this release has no verified native mapping. The shipped
Wasm fast paths remain active. No indexer code or reorg settings change.

For an optional local language model pass `--adviser /absolute/path/to/adapter`
to decide or bench. Only an unavailable RPC triggers this executable. It reads
a JSON task, thread count and memory budget from stdin and returns JSON such
as `{"polling_ms":15000}`. Only 10000 and 15000 are accepted. Use a trusted,
offline adapter. It runs with your account's permissions. No model or remote
inference service is bundled. Bench recomputes its plan from its own scan,
so editing plan.json cannot inject settings.

## Read the receipt

Bench checks the quickstart release and stock SHA256 digests, then creates
three new databases in sequence. A loopback proxy pins the public Tenderly
mainnet head to 6179190. The bundled Gravatar deployment starts at 6175295.
Time covers deploy through the first successful quickstart query at the end
block. Throughput divides the inclusive range by that duration. Peak KiB is
the node process lifetime high-water RSS. WAL bytes are the change in the
scratch cluster's insertion position, including metadata. They approximate
write volume. Network variation and polling affect these single observations.
Every timing includes host load. Bench checks the exclusive marker and load
at timing boundaries and refuses a busy host.

The output directory must be new. Keep it private because it contains
disposable databases, credentials and logs. Share only profile.json, plan.json
and receipt.json. Only matching nonempty stock, baseline and candidate proofs
at the same block hash yield verified.env. A match says nothing about other
deployments or speed. The operator's baseline is untouched.

Bench runs `scripts/tune.sh rollback` automatically from its running tuned
scratch directory. It uses the preverified stock binary or invokes quickstart
prepare-rollback if missing. Quickstart rollback replaces the scratch launcher,
dropping all its overrides, then restarts and queries the same database.
Tune checks the block, proof, entity count and sorted Gravatar query digest.
It never edits the original configuration. All trial services stop on exit.
The rollback command requires a running tune scratch directory and its proxy.

The VM option restricts CPU affinity to four logical CPUs and virtual address
space to 8 GiB per process. It also caps the plan at 8 GiB and uses conservative
disk concurrency. Physical I/O still uses the host disk. This profile does
not simulate SATA latency or enforce aggregate memory. The benchmark currently
supports Gravatar only. Base requires a separate deployment and RPC fixture.

Run `python3 -m unittest discover -s scripts -p test_tune.py` from the checkout.

## Gravatar measurements

Measured on 2026-12-29 with PostgreSQL 17.12 and v0.45.0-bloodrust.2.
Each receipt includes wall time, peak RSS, WAL bytes, load averages and rollback
snapshots. The exclusive marker was absent. All six proofs matched at 6179190.

| Profile | Baseline blocks/s | Tuned blocks/s | Stock blocks/s | Rollback seconds |
| --- | ---: | ---: | ---: | ---: |
| [ThinkPad](tune/thinkpad/receipt.json) | 440.14 | 416.23 | 440.00 | 0.616 |
| [Constrained](tune/constrained/receipt.json) | 416.79 | 440.38 | 440.48 | 0.515 |

Inferred from the mixed results, there is no consistent speedup here.
The [ThinkPad plan](tune/thinkpad/plan.json) has a larger pool and cache
than the [constrained plan](tune/constrained/plan.json).
