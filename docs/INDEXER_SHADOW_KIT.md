# Two-minute indexer shadow kit

Run stock v0.45.0 and v0.45.0-bloodrust.2 against the same unmodified Wasm deployment. The quick path assumes the dependencies are installed. Archive sync time depends on the deployment and provider.

## Quick start on Linux amd64

Use an unprivileged account on a disposable, firewalled host. Graph-node listens on all interfaces, including its unauthenticated admin API. Block inbound access. Use a dedicated read-only RPC endpoint with enough quota for both nodes.

Put PostgreSQL 17 server and client tools (including contrib), Kubo, Bash and Python 3 on PATH. Set `STOCK_BIN` to the stock executable and `BLOOD_BIN` to the [verified release executable](bloodrust-pass2-combined.md). Use absolute paths and export both variables. For the fixture, also install Foundry, solc 0.8.28 and Node, then export `NODE_MODULES` pointing at a directory containing @graphprotocol/graph-cli and graph-ts.

```bash
scripts/bench-my-subgraph.sh --fixture
```

The runner creates a private SCRAM-authenticated cluster on loopback with separate databases, a fresh IPFS repository and dynamically selected ports. It clears inherited database settings. The fixture starts Anvil, builds the repo's ERC-20 mapping once and uploads it to offline IPFS. Normal exit, failure and interruption stop the children and remove the run directory under `.tmp-demo`. No production database URL is needed.

## Bring a deployment

Export `RPC_URL` privately. Pass the deployment CID or a single-root IPFS CAR containing the manifest and all referenced files. CID mode uses online Kubo and needs reachable providers. CAR mode uses offline Kubo. Use the manifest network and earliest start block. Choose a finalized end block within retained history. These bounds select checkpoints and timing, leaving the manifest unchanged. A live deployment can advance past the target between polls.

```bash
scripts/bench-my-subgraph.sh "$CID_OR_CAR" --network "$NETWORK" --start "$START" --end "$END"
```

**pops.one uniswap-v4-base-3** uses a graft. With `BASE_ARCHIVE_RPC` already exported, run the following from the repo. The example uses the manifest's graft height and later ArrakisHookFactory start block as bounds. Allow ample disk and RPC quota for the parent sync. The timeout in seconds applies separately to parent and child.

```bash
RPC_URL="$BASE_ARCHIVE_RPC" scripts/bench-my-subgraph.sh Qmbsc6XQWbiv4DfLVfaNciScqYLyDWUYjWzrFBbzzmRsMB --network base --graft-base QmS1ehFzXTD9eA1f1EgjZvdyAj2EHtVNMrEN91H3pLuHMy --start 26990278 --end 28450225 --timeout 86400
```

This command is inferred from the supplied manifest. No local Base replay was available. It assumes the parent is independently deployable and both deployments are retrievable. Parent indexing can continue during child timing.

## Read the result

Progress on stderr shows committed heads, which can jump in batches. Stdout contains the [measured native run](demo-plate-shadow-race.txt). Wall time starts at each deploy request and ends at the first observed head at or above the target. Throughput divides observed block coverage by elapsed time. CPU is process user plus system time over that interval. Peak RSS is the process high-water mark since launch. Neither includes Postgres or Kubo. The nodes compete for host resources, so treat this as a single paired observation.

For each checkpoint the runner obtains one canonical block hash from RPC and asks both index-node APIs for `proofOfIndexing` with the same deployment, height and hash and no indexer argument. Missing, malformed or unequal proofs fail the command. Compare within a run because fresh Anvil blocks can have different hashes.

## Optional containers and rollback

Add `--docker` to run the supplied executables read-only in separate Debian containers with Linux host networking. This needs a local Docker daemon and host access to container process statistics. Postgres, Kubo and fixture tooling still run natively.

For a separate candidate image, build from the repo root.

```bash
docker build --platform linux/amd64 -f Dockerfile.bloodrust -t ghcr.io/nuthatch-org/graph-node:v0.45.0-bloodrust.2 .
```

Docker was unavailable to the worker on this host. Neither the Dockerfile build nor container mode was tested. The tag is a build target. The image verifies the published binary checksum and runs as a non-root user. Supply graph-node flags or its native environment directly, including writable paths if needed. The image has no wrapper to translate other images' environment conventions.

Inferred rollback procedure for the same v0.45.0 schema: retain the stock executable or image digest and configuration. Stop the candidate and restart stock with the same settings. No separate database migration is introduced by this kit. Rehearse on a copy before switching a live indexer. The race uses fresh databases and does not test an in-place rollback.
