#!/usr/bin/env bash
# Differential Proof of Indexing oracle: index the same chain with a stock and a
# candidate graph-node, each into a fresh database, and compare what they wrote.
#
# Needs: a running Postgres (superuser, via PGHOST/PGPORT/PGUSER/PGPASSWORD;
# set PGPASSWORD even with trust auth, graph-node requires one in its URL) and
# IPFS (IPFS_URL), plus anvil, forge and cast on PATH, psql, python3, curl, and
# node_modules holding graph-cli and graph-ts (NODE_MODULES).
#
#   STOCK_BIN, BLOOD_BIN  prebuilt binaries (default: build both, stock from STOCK_REF)
#   STOCK_REF             git ref for the stock build (default: origin/master)
#   BLOCKS, EVENTS        dataset size (default 5000 blocks, 20 logs per block)
#   RUNS                  runs per binary; every run is checked (default 1)
#   OUT                   where logs, dumps and timings go (default: new temp dir)
#   PROFILE_HOOK          optional command run in the background as `hook PID OUT`
#   PG_TEMPLATE           0 (default): fresh database and migrations per run;
#                         1: copy a migrated template (scripts/pg_template.sh);
#                         blood: template for blood runs only, so the checks
#                         compare it against the fresh-database stock runs
set -euo pipefail

ROOT=$(cd "$(dirname "$0")/.." && pwd)
SRC=$ROOT/scripts/poi_oracle
BLOCKS=${BLOCKS:-5000}
EVENTS=${EVENTS:-20}
RUNS=${RUNS:-1}
OUT=${OUT:-$(mktemp -d "${TMPDIR:-/tmp}/poi-oracle.XXXXXX")}
mkdir -p "$OUT"
export PGHOST=${PGHOST:-127.0.0.1} PGPORT=${PGPORT:-5432} PGUSER=${PGUSER:-graph}
IPFS_URL=${IPFS_URL:-http://127.0.0.1:5001}
ANVIL_PORT=${ANVIL_PORT:-18545}
HTTP_PORT=${HTTP_PORT:-18000} ADMIN_PORT=${ADMIN_PORT:-18020}
INDEX_PORT=${INDEX_PORT:-18030} METRICS_PORT=${METRICS_PORT:-18040}
NODE_MODULES=${NODE_MODULES:?set NODE_MODULES to a node_modules with graph-cli and graph-ts}
TIMEOUT=${TIMEOUT:-600}
PG_TEMPLATE=${PG_TEMPLATE:-0}
case $PG_TEMPLATE in 0 | 1 | blood) ;; *) echo "PG_TEMPLATE must be 0, 1 or blood" >&2; exit 2 ;; esac
. "$ROOT/scripts/pg_template.sh"

ANVIL_PID= NODE_PID= DB=
cleanup() {
  [ -n "$NODE_PID" ] && kill "$NODE_PID" 2>/dev/null && wait "$NODE_PID" 2>/dev/null
  [ -n "$ANVIL_PID" ] && kill "$ANVIL_PID" 2>/dev/null
  [ -n "$DB" ] && dropdb --if-exists --force "$DB"
  return 0
}
trap cleanup EXIT

# --- binaries ---------------------------------------------------------------
if [ -z "${STOCK_BIN:-}" ]; then
  mkdir -p "$OUT/stock-src"
  git -C "$ROOT" archive "${STOCK_REF:-origin/master}" | tar -x -C "$OUT/stock-src"
  (cd "$OUT/stock-src" && CARGO_TARGET_DIR="$OUT/target-stock" cargo build --release --locked -p graph-node --bin graph-node)
  STOCK_BIN=$OUT/target-stock/release/graph-node
fi
if [ -z "${BLOOD_BIN:-}" ]; then
  (cd "$ROOT" && CARGO_TARGET_DIR="$OUT/target-blood" cargo build --release --locked -p graph-node --bin graph-node)
  BLOOD_BIN=$OUT/target-blood/release/graph-node
fi

# --- dataset: one anvil chain shared by every run ---------------------------
RPC=http://127.0.0.1:$ANVIL_PORT
if curl -s -o /dev/null "$RPC"; then echo "port $ANVIL_PORT is already in use" >&2; exit 1; fi
anvil --port "$ANVIL_PORT" --silent >"$OUT/anvil.log" 2>&1 &
ANVIL_PID=$!
for _ in $(seq 100); do cast block-number --rpc-url "$RPC" >/dev/null 2>&1 && break; sleep 0.1; done

mkdir -p "$OUT/contract/src" "$OUT/subgraph/generated"
cp "$SRC/Token.sol" "$OUT/contract/src/"
(cd "$OUT/contract" && forge build -q --use 0.8.28)
CODE=$(cd "$OUT/contract" && forge inspect --use 0.8.28 Token bytecode)
SELECTOR=$(cast sig 'batch(uint256,uint256)')
read -r ADDRESS START END < <(python3 -I "$SRC/gen_chain.py" "$RPC" "$CODE" "$BLOCKS" "$EVENTS" "${SELECTOR#0x}")
echo "dataset: anvil, contract $ADDRESS, blocks $START..$END, $((BLOCKS * EVENTS)) Transfer logs"

# --- subgraph build + upload (once, so every run deploys the same hash) ------
cp "$SRC/schema.graphql" "$SRC/mapping.ts" "$SRC/Token.json" "$OUT/subgraph/"
sed -e "s/@ADDRESS@/$ADDRESS/" -e "s/@START@/$START/" -e "s/@END@/$END/" \
  "$SRC/subgraph.template.yaml" >"$OUT/subgraph/subgraph.yaml"
ln -sfn "$NODE_MODULES" "$OUT/subgraph/node_modules"
(cd "$OUT/subgraph" && node_modules/.bin/graph codegen --skip-migrations &&
  node_modules/.bin/graph build --ipfs "$IPFS_URL") >"$OUT/graph-build.log" 2>&1 ||
  { cat "$OUT/graph-build.log" >&2; exit 1; }
HASH=$(grep -oE 'Qm[1-9A-HJ-NP-Za-km-z]{44}' "$OUT/graph-build.log" | tail -1)
echo "deployment: $HASH"

q() { psql -d "$DB" -X -At -v ON_ERROR_STOP=1 -c "$1"; }

admin() {
  curl -sf -H 'content-type: application/json' "http://127.0.0.1:$ADMIN_PORT" \
    -d "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"$1\",\"params\":$2}"
}

# --- templates, built before any run -----------------------------------------
STOCK_TPL= BLOOD_TPL=
template() {
  local t0 t1
  t0=$(date +%s.%N)
  TPL=$(IPFS_URL=$IPFS_URL PGT_ADMIN_PORT=$ADMIN_PORT pgt_ensure "$1")
  t1=$(date +%s.%N)
  echo "template $TPL for $1 ready in $(awk -v a="$t0" -v b="$t1" 'BEGIN {printf "%.2f", b - a}')s"
}

# --- one indexing run --------------------------------------------------------
run() {
  local label=$1 bin=$2 dir=$OUT/$1
  mkdir -p "$dir"
  DB="poi_oracle_$$_${label//-/_}"
  local tpl=$STOCK_TPL s0 s1
  [[ $label == blood-* ]] && tpl=$BLOOD_TPL
  s0=$(date +%s.%N)
  if [ -n "$tpl" ]; then
    createdb -T "$tpl" "$DB"
  else
    createdb -T template0 -E UTF8 --lc-collate=C --lc-ctype=C "$DB"
    for ext in $PGT_EXTENSIONS; do q "create extension $ext" >/dev/null; done
  fi

  local url="postgresql://$PGUSER${PGPASSWORD:+:$PGPASSWORD}@$PGHOST:$PGPORT/$DB"
  GRAPH_LOG=info ETHEREUM_REORG_THRESHOLD=50 "$bin" \
    --postgres-url "$url" --ethereum-rpc "localnet:$RPC" --ipfs "$IPFS_URL" \
    --http-port "$HTTP_PORT" --admin-port "$ADMIN_PORT" \
    --index-node-port "$INDEX_PORT" --metrics-port "$METRICS_PORT" >"$dir/graph-node.log" 2>&1 &
  NODE_PID=$!
  for _ in $(seq 300); do
    admin subgraph_create '{"name":"poi/oracle"}' >"$dir/create.json" 2>/dev/null && break
    kill -0 "$NODE_PID" || { tail -20 "$dir/graph-node.log" >&2; exit 1; }
    sleep 0.1
  done
  # Database creation plus graph-node startup, which runs any migrations.
  s1=$(date +%s.%N)

  local t0 t1 head
  t0=$(date +%s.%N)
  admin subgraph_deploy "{\"name\":\"poi/oracle\",\"ipfs_hash\":\"$HASH\"}" >"$dir/deploy.json"
  if [ -n "${PROFILE_HOOK:-}" ]; then "$PROFILE_HOOK" "$NODE_PID" "$dir" & fi
  while :; do
    head=$(q "select coalesce(max(block_number), -1) from subgraphs.head" 2>/dev/null || echo -1)
    [ "$head" -ge "$END" ] && break
    kill -0 "$NODE_PID" || { tail -20 "$dir/graph-node.log" >&2; exit 1; }
    t1=$(date +%s.%N)
    if awk -v a="$t0" -v b="$t1" -v m="$TIMEOUT" 'BEGIN {exit !(b - a > m)}'; then echo "sync timed out at block $head" >&2; exit 1; fi
    sleep 0.05
  done
  t1=$(date +%s.%N)
  local rss
  rss=$(awk '/VmHWM/ {print $2}' "/proc/$NODE_PID/status")
  local cpu
  cpu=$(awk -v hz="$(getconf CLK_TCK)" '{printf "%.2f", ($14 + $15) / hz}' "/proc/$NODE_PID/stat")
  sleep 1 # let trailing log lines land
  kill "$NODE_PID"
  wait "$NODE_PID" 2>/dev/null || true
  NODE_PID=

  local ns
  ns=$(q "select name from public.deployment_schemas where subgraph = '$HASH'")
  q "select encode(digest, 'hex'), id from $ns.\"poi2\$\" where upper_inf(block_range) order by id" >"$dir/poi_live"
  q "select id, encode(digest, 'hex'), block_range from $ns.\"poi2\$\" order by id, lower(block_range)" >"$dir/poi_rows"
  q "select vid, id, lower(block_range) from $ns.\"poi2\$\" order by vid" >"$dir/poi_vids"
  : >"$dir/entities"
  local table
  for table in $(q "select tablename from pg_tables where schemaname = '$ns' and tablename not in ('poi2\$', 'data_sources\$') order by 1"); do
    # Without vid, sorted by content: stock graph-node itself hands out vids in
    # a different order within a block from one run to the next.
    q "select (to_jsonb(t) - 'vid')::text from $ns.\"$table\" t order by 1" >"$dir/table.$table"
    echo "$table rows=$(wc -l <"$dir/table.$table") md5=$(md5sum <"$dir/table.$table" | cut -d' ' -f1)" >>"$dir/entities"
  done
  q "select entity_count from subgraphs.head order by id" >"$dir/entity_count"
  q "select id, block_number, encode(block_hash, 'hex') from subgraphs.head order by id" >"$dir/head"
  q "select count(*) from subgraphs.subgraph_error" >"$dir/error_rows"
  grep -c ' ERRO ' "$dir/graph-node.log" >"$dir/erro_lines" || true
  dropdb --force "$DB"
  DB=
  echo "$label seconds=$(awk -v a="$t0" -v b="$t1" 'BEGIN {printf "%.2f", b - a}') peak_rss_kb=$rss cpu_seconds=$cpu setup_seconds=$(awk -v a="$s0" -v b="$s1" 'BEGIN {printf "%.3f", b - a}') template=${tpl:-none}" | tee -a "$OUT/timings"
}

: >"$OUT/timings"
if [ "$PG_TEMPLATE" = 1 ]; then template "$STOCK_BIN"; STOCK_TPL=$TPL; fi
if [ "$PG_TEMPLATE" != 0 ]; then template "$BLOOD_BIN"; BLOOD_TPL=$TPL; fi
for i in $(seq "$RUNS"); do
  run "stock-$i" "$STOCK_BIN"
  run "blood-$i" "$BLOOD_BIN"
done

# --- the seven checks --------------------------------------------------------
FAIL=0
check() {
  local name=$1 file=$2 i label
  for i in $(seq "$RUNS"); do
    for label in "stock-$i" "blood-$i"; do
      # An empty dump would compare equal to another empty dump, so reject it.
      if [ ! -s "$OUT/$label/$file" ] || ! cmp -s "$OUT/stock-1/$file" "$OUT/$label/$file"; then
        echo "FAIL $name ($label differs from stock-1 or is empty)"
        FAIL=1
        return
      fi
    done
  done
  echo "PASS $name  md5=$(md5sum <"$OUT/stock-1/$file" | cut -d' ' -f1)"
}
check "1/7 poi2\$ live digest" poi_live
check "2/7 poi2\$ version rows" poi_rows
check "3/7 poi2\$ vids" poi_vids
check "4/7 entity table content and row counts" entities
check "5/7 entity_count" entity_count
check "6/7 subgraphs.head" head
errors=$(cat "$OUT"/{stock,blood}-*/error_rows "$OUT"/{stock,blood}-*/erro_lines | awk '{s += $1} END {print s}')
if [ "$errors" = 0 ]; then
  echo "PASS 7/7 no subgraph_error rows, no ERRO log lines"
else
  echo "FAIL 7/7 $errors subgraph_error rows or ERRO log lines"
  FAIL=1
fi
echo "--- stock-1 values"
cat "$OUT/stock-1/poi_live" "$OUT/stock-1/entities"
echo "entity_count=$(cat "$OUT/stock-1/entity_count") head=$(cat "$OUT/stock-1/head")"
echo "output: $OUT"
exit $FAIL
