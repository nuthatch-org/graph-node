# Template databases for test and bench runs

Instead of creating an empty database and migrating it for every run, migrate
one template and copy it with `CREATE DATABASE ... TEMPLATE`. Both uses are
opt-in; without them nothing changes.

PoI oracle (`scripts/poi_oracle.sh`):

```sh
PG_TEMPLATE=1 ...       # every run starts from the template
PG_TEMPLATE=blood ...   # only blood runs do; the seven checks then compare
                        # them against the fresh-database stock runs
```

Each timing line reports `setup_seconds` (database creation plus graph-node
startup, including migrations) separately from `seconds` (indexing).

Integration tests, against the Postgres on port 3011:

```sh
export PGHOST=127.0.0.1 PGPORT=3011 PGUSER=graph-node PGPASSWORD=let-me-in
export IPFS_URL=http://127.0.0.1:3001
# `just test-integration` refuses to start without this one.
export THEGRAPH_STORE_POSTGRES_DIESEL_URL=postgresql://graph-node:let-me-in@127.0.0.1:3011/graph-node
cargo build -p graph-node --bin graph-node
GRAPH_TEST_DB_TEMPLATE=$(scripts/pg_template.sh ensure target/debug/graph-node) \
  just test-integration
```

The template name hashes the graph-node binary (which embeds the migrations),
the Postgres and extension versions and a few server settings, so changing any
of them builds a new one. The template accepts no connections. Old templates
are not removed; drop them with `dropdb`.

## Measured

ThinkPad, 30 December 2026 local time, `PG_TEMPLATE=blood RUNS=7 BLOCKS=1000`:
7 interleaved pairs under the exclusive bench flag, the same graph-node binary
on both sides, 1-minute load 3.95 at the start and 2.87 at the end.

| | Fresh database | Template | Label |
| --- | --- | --- | --- |
| `setup_seconds`, median (min to max) | 0.559 (0.537 to 0.694) | 0.373 (0.367 to 0.396) | measured |
| Indexing `seconds`, median (min to max) | 4.88 (4.75 to 5.00) | 4.89 (4.78 to 5.43) | measured |
| Peak RSS KiB, median (min to max) | 123072 (119444 to 124352) | 119884 (117980 to 124052) | measured |

The saving is about 0.19 s per run (measured). All 14 runs completed and the
oracle's seven checks passed, including per-block PoI rows.

A new graph-node binary needs a new template, which costs about one fresh setup.
So a hill-climb that runs each candidate only once or twice gains nothing and
can lose (inferred).

## Rejected

- Template in CI: each job starts an empty Postgres and migrates once.
- Keying the template on `store/postgres/migrations`: a prebuilt stock binary
  can embed other migrations than the checkout holds.
- `graphman database migrate` to build it: a second binary the oracle does not
  build, and its migrations could differ from the graph-node under test.

## Limits

- The template lives in a running server. A new cluster (a CI service
  container, `bench-my-subgraph.sh`, the quickstart) has nothing to copy, and
  building a template there costs more than migrating once. CI workflows are
  therefore unchanged and this does not speed up GitHub Actions.
- Single shard only: a sharded setup stores database names in its foreign
  servers, which a copy would keep.

## Tests

`scripts/test_pg_template.sh` starts its own throwaway Postgres and checks
reuse, rebuilds, isolation and failed migrations. It needs no graph-node build.
