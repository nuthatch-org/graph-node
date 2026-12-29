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
cargo build -p graph-node --bin graph-node
GRAPH_TEST_DB_TEMPLATE=$(scripts/pg_template.sh ensure target/debug/graph-node) \
  just test-integration
```

The template name hashes the graph-node binary (which embeds the migrations),
the Postgres and extension versions and a few server settings, so changing any
of them builds a new one. The template accepts no connections. Old templates
are not removed; drop them with `dropdb`.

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
