# Self-host your subgraph in under 5 minutes

This guide runs [graph-node v0.45.0-bloodrust.2](https://github.com/nuthatch-org/graph-node/releases/tag/v0.45.0-bloodrust.2)
with a disposable PostgreSQL database, deploys the Gravatar subgraph, and queries real Ethereum mainnet data.

The example is [The Graph's Gravatar subgraph](https://github.com/graphprotocol/example-subgraphs/tree/989cb232f3b744b8cf658cadbf3df63d1f698fb0/ethereum/gravatar)
(MIT license). Its original mapping records profiles created or updated by the Gravity contract
`0x2E645469f354BB4F5c8a05B3b30A929361cf77eC`. For this quickstart, the manifest starts at Ethereum block
**6175295**, where the profile with ID 2 was created, and stops before block **6179191**.
This limits the first query to a small range of real chain data.

## Prerequisites

- Linux x86_64 with glibc 2.30 or newer, as a non-root user.
- Bash, curl, Python 3, tar, and coreutils.
- PostgreSQL with the server, client, and contrib extensions. Put `initdb`, `pg_ctl`, `postgres`, and `psql` on PATH. On Debian and Ubuntu:

```bash
sudo apt-get install postgresql postgresql-client
```

No build tools, Node.js, or IPFS installation are needed.

**Security:** graph-node listens on all network interfaces, and its admin API has no authentication.
Run this demo on a machine with a firewall that blocks inbound access to ports 45400, 45420, 45430,
45440, and 45450. PostgreSQL and the bundled subgraph file server listen only on 127.0.0.1.

The demo uses its own ports and data directory. It ignores inherited PostgreSQL and graph-node
environment settings so that it does not connect to an existing database.

## One command

Start in a new, empty directory:

```bash
curl -fLO https://raw.githubusercontent.com/nuthatch-org/graph-node/bloodrust/main/scripts/quickstart.sh
bash quickstart.sh
```

The script stays available in the same directory for rollback and cleanup.

## Step by step

Start in a new, empty directory. Download the script, which also contains the compiled example subgraph:

<!-- timed: Get the quickstart script -->
```bash
curl -fLO https://raw.githubusercontent.com/nuthatch-org/graph-node/bloodrust/main/scripts/quickstart.sh
```

### 1. Download and verify graph-node

<!-- timed: Download and verify binary -->
```bash
bash quickstart.sh download
```

This downloads the portable release binary as `./graph-node` and checks its SHA256 against:

```text
ff74de99bc41725fb730f2f33648f93e048569b29e65012c2563058c2ff34389
```

The script stops if the checksum does not match. The binary uses only the standard system libraries.

### 2. Start a throwaway PostgreSQL database

<!-- timed: Start PostgreSQL -->
```bash
bash quickstart.sh postgres
```

The database is stored in `.quickstart/pg` and listens on `127.0.0.1:55441`, with a randomly generated password.

### 3. Start graph-node with an RPC endpoint

The default RPC endpoint is the keyless public endpoint `https://gateway.tenderly.co/public/mainnet`.
To use another Ethereum mainnet archive RPC, run `export RPC_URL='https://your-rpc.example'` before this step.
Public endpoints can rate-limit requests; use your own provider for sustained indexing.

<!-- timed: Start graph-node -->
```bash
bash quickstart.sh node
```

graph-node initializes the empty database. For this disposable demo, `ETHEREUM_REORG_THRESHOLD` is 10
instead of the default 250, which shortens startup. Use the default for production. The script also limits
RPC scans to 1,000 blocks to respect the public endpoint's range limit.

### 4. Deploy the subgraph

<!-- timed: Deploy subgraph -->
```bash
bash quickstart.sh deploy
```

The script serves the bundled, checksum-verified subgraph files locally, so deployment does not depend on
a public IPFS gateway. The deployment ID is `QmZt322er3sAga3mqrdSodppQLspHuqytwQBYvENt2Jd8H`.

### 5. Run the first query

<!-- timed: Wait and run first query -->
```bash
bash quickstart.sh query
```

This waits until indexing reaches the end of the example range and prints the result. You can repeat the
query at any time:

```bash
curl -sS http://127.0.0.1:45400/subgraphs/name/quickstart \
  -H 'content-type: application/json' \
  -d '{"query":"{ gravatars(first: 10, orderBy: id, orderDirection: asc) { id owner displayName imageUrl } }"}'
```

The first entry is profile `0x2`, with display name `myname`.

## Measured run

A step-by-step run from an empty directory on 29 December 2026, starting at 12:27:08 EET,
returned the first query in **14.24 seconds**. The host was a shared Linux x86_64 machine with
PostgreSQL 16. The prerequisites were already installed. The run used the default keyless RPC endpoint.
The quickstart script had not yet been published, so it was copied from the local checkout; the time to
download that small script from GitHub is not included.

| Step | Start (EET) | End (EET) | Seconds |
|---|---|---|---:|
| Get the quickstart script (local copy) | 12:27:08.961 | 12:27:08.971 | 0.01 |
| Download and verify graph-node | 12:27:08.972 | 12:27:11.227 | 2.25 |
| Start PostgreSQL | 12:27:11.227 | 12:27:13.366 | 2.14 |
| Start graph-node | 12:27:13.366 | 12:27:16.313 | 2.95 |
| Deploy subgraph | 12:27:16.313 | 12:27:16.760 | 0.45 |
| Wait for indexing and run first query | 12:27:16.761 | 12:27:23.206 | 6.44 |
| **Total** | **12:27:08.961** | **12:27:23.206** | **14.24** |

A separate one-command run from another empty directory completed in 15.82 seconds.

All six returned profiles, including their IDs, owners, display names, and image URLs, matched the
six contract events retrieved independently from `https://rpc.mevblocker.io` between blocks 6175295
and 6179190. The subgraph reported no indexing errors.

## Deploy your own subgraph

The bundled file server only serves the Gravatar example. To index your own subgraph, run a separate
graph-node with your own PostgreSQL database and IPFS server. Set `--ipfs https://ipfs.thegraph.com` to
read a subgraph already published to public IPFS, or upload your build to a local IPFS node with
`graph build --ipfs http://127.0.0.1:5001` and set `--ipfs http://127.0.0.1:5001`.
Configure the network named in your subgraph manifest.

With default graph-node ports, create and deploy the subgraph as follows. This path for your own
subgraph was not part of the timed run.

```bash
curl -sS http://127.0.0.1:8020 -H 'content-type: application/json' \
  -d '{"jsonrpc":"2.0","id":1,"method":"subgraph_create","params":{"name":"my/subgraph"}}'

curl -sS http://127.0.0.1:8020 -H 'content-type: application/json' \
  -d '{"jsonrpc":"2.0","id":1,"method":"subgraph_deploy","params":{"name":"my/subgraph","ipfs_hash":"YOUR_SUBGRAPH_IPFS_HASH","version_label":"v1"}}'
```

Query it at `http://127.0.0.1:8000/subgraphs/name/my/subgraph`.

## Roll back to stock graph-node

`v0.45.0-bloodrust.2` adds no database migrations or schema changes compared with stock graph-node
`v0.45.0`. Rolling back requires stopping graph-node and starting the stock binary against the same database.
Do not delete the database.

Download and verify the official stock binary. This extracts it from the official container image without
requiring Docker. You can do this in advance so that the switch itself is immediate:

```bash
bash quickstart.sh prepare-rollback
```

Switch to stock and repeat the query:

```bash
bash quickstart.sh rollback
```

In the test run, downloading the stock binary took 5.85 seconds. The rollback itself, including restarting
the node and repeating the query, took 3.99 seconds and returned identical data. The database migrations
and schema were unchanged.

If you are upgrading an existing installation, keep a copy of your current stock binary before replacing it,
keep your existing configuration, and switch back to that saved binary to roll back. Do not use the reduced
demo reorg threshold or create a new database for an existing installation.

## Docker (untested)

**The Docker path has not been tested.** The measurements above are for the native binary.
Docker is available as an alternative on Linux x86_64. Build the image from the root of a checkout of this repository:

```bash
docker build --platform linux/amd64 -f Dockerfile.bloodrust -t graph-node:v0.45.0-bloodrust.2 .
```

The [Dockerfile](../Dockerfile.bloodrust) downloads the same release binary and verifies the same SHA256
while building. Then, from the empty directory containing `quickstart.sh`:

```bash
bash quickstart.sh export-docker

docker network create subgraph-quickstart
export DEMO_PG_PASSWORD="$(python3 -c 'import secrets; print(secrets.token_hex(16))')"

docker run -d --name subgraph-postgres --network subgraph-quickstart \
  -e POSTGRES_USER=graph -e POSTGRES_DB=graph -e POSTGRES_PASSWORD="$DEMO_PG_PASSWORD" \
  postgres:16

docker run -d --name subgraph-ipfs --network subgraph-quickstart \
  -v "$PWD/.docker-subgraph:/subgraph:ro" \
  python:3.12-slim python /subgraph/ipfs.py /subgraph/subgraph.json 45470

until docker exec subgraph-postgres pg_isready -h 127.0.0.1 -U graph -d graph; do sleep 1; done

RPC_URL="${RPC_URL:-https://gateway.tenderly.co/public/mainnet}"
export POSTGRES_URL="postgresql://graph:$DEMO_PG_PASSWORD@subgraph-postgres:5432/graph"
export ETHEREUM_RPC="mainnet:$RPC_URL"

docker run -d --name subgraph-node --platform linux/amd64 --network subgraph-quickstart \
  -p 127.0.0.1:45400:8000 -p 127.0.0.1:45420:8020 \
  -e POSTGRES_URL -e ETHEREUM_RPC \
  -e ETHEREUM_REORG_THRESHOLD=10 \
  -e GRAPH_ETHEREUM_MAX_BLOCK_RANGE_SIZE=1000 \
  -e ETHEREUM_POLLING_INTERVAL=5000 \
  graph-node:v0.45.0-bloodrust.2 --ipfs http://subgraph-ipfs:45470
```

Wait until `docker logs subgraph-node` shows that the admin server has started, then:

```bash
bash quickstart.sh deploy
```

The `deploy` command communicates with the same local admin port. Wait until indexing finishes, then use the `curl`
query from step 5.

To roll back the Docker installation, using the same PostgreSQL container:

```bash
docker pull graphprotocol/graph-node@sha256:b0436347fb24f9ae45b6d3959cac97bf60b3238ad1633a875c118ff86a07a0d3
docker stop subgraph-node
docker rm subgraph-node
docker run -d --name subgraph-node --platform linux/amd64 --network subgraph-quickstart \
  -p 127.0.0.1:45400:8000 -p 127.0.0.1:45420:8020 \
  -e POSTGRES_URL -e ETHEREUM_RPC \
  -e ETHEREUM_REORG_THRESHOLD=10 \
  -e GRAPH_ETHEREUM_MAX_BLOCK_RANGE_SIZE=1000 \
  -e ETHEREUM_POLLING_INTERVAL=5000 \
  --entrypoint /usr/local/bin/graph-node \
  graphprotocol/graph-node@sha256:b0436347fb24f9ae45b6d3959cac97bf60b3238ad1633a875c118ff86a07a0d3 \
  --ipfs http://subgraph-ipfs:45470
```

Remove the Docker demo and its disposable database with:

```bash
docker rm -f -v subgraph-node subgraph-ipfs subgraph-postgres
docker network rm subgraph-quickstart
unset POSTGRES_URL ETHEREUM_RPC DEMO_PG_PASSWORD
```

## Stop and remove the native demo

```bash
bash quickstart.sh stop
```

After this command, delete the demo directory if you no longer need its data. This affects only the
database created by this quickstart.
