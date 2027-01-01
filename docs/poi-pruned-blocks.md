# POI for pruned blocks

`proofOfIndexing` and `publicProofsOfIndexing` answer a block below the
deployment's earliest retained block with a POI hashed from incomplete data,
and report no error (graphprotocol/graph-node#6751). The upstream fix,
graphprotocol/graph-node#6764, changes API responses and is not merged, so here
it is behind `GRAPH_STORE_REFUSE_PRUNED_POI`, which is off by default. See
[environment variables](environment-variables.md).

## Measured, 2027-01-01

Builds (`cargo build --release -p graph-node`):

| Name      | Source                                             |
| --------- | -------------------------------------------------- |
| upstream  | graphprotocol/graph-node `b87b4c0c3`               |
| candidate | `v0.45.0-bloodrust.4` candidate `0f82a1585` (#93)  |
| guarded   | `bloodrust/main` `71835c727` with the guard added  |

The chain is a local anvil. The subgraph in `tests/poi-prune` has
`prune: auto` and a block handler, with `startBlock: 1`. Upstream and candidate
each index it into their own disposable database. POIs are read at head 590,
before any pruning. The chain then advances to 601, where both builds prune on
their own and report block 101 as the earliest retained one. Both APIs are then
read for every block from 0 to 601.

| Block | Upstream and candidate, guard off      | Guard on, `proofOfIndexing` | Guard on, `publicProofsOfIndexing` |
| ----- | -------------------------------------- | --------------------------- | ---------------------------------- |
| 99    | POI that differs from before the prune | `null`                      | GraphQL error                      |
| 100   | POI that differs from before the prune | `null`                      | GraphQL error                      |
| 101   | same POI as before the prune           | same as upstream            | same as upstream                   |
| 102   | same POI as before the prune           | same as upstream            | same as upstream                   |

- The candidate behaves as upstream does. Both APIs gave identical answers for
  blocks 0..601: candidate on its own database, candidate on the database
  upstream had pruned, guarded build with the guard off on that database, and
  upstream again afterwards.
- Retained blocks: POIs for 101..590 did not change with the prune, and
  upstream and candidate agree on 101..601. Their `poi2$` and `counter` rows
  visible at retained blocks are identical.
- Wrong POIs: upstream answers 100 of the 101 blocks below 101 differently from
  before the prune, on both APIs. Block 0 matches only because it is below the
  start block and never had any data.
- With the guard on, `publicProofsOfIndexing` fails the whole request with
  ``Null value resolved for non-null field `proofOfIndexing` ``, including the
  answers for retained blocks in the same batch. Upstream #6764 has the same
  result type, so it would behave the same (inferred from the code, not run).

Not covered: a real chain, more than one causality region, grafted or copied
deployments, and a query that runs while a prune is deleting rows.

## Reproducing

Needs PostgreSQL server binaries, Kubo, anvil and Node.js. Everything else is
created under `--work`, on ports 25432, 25001, 25002, 25545 and 26000-26204.

```sh
(cd tests/poi-prune && npm ci && npx graph codegen)
python3 tests/poi-prune/check.py \
  --upstream /path/to/upstream/graph-node \
  --candidate /path/to/candidate/graph-node \
  --fixed /path/to/guarded/graph-node \
  --pg-bin /usr/lib/postgresql/17/bin \
  --graph-cli "$PWD/tests/poi-prune/node_modules/.bin/graph" \
  --work /tmp/poi-prune-run
```

It prints one `PASS` or `FAIL` line per check, writes sampled answers to
`results.json` in the work directory and exits non-zero if a check fails.
