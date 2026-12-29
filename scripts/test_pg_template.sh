#!/usr/bin/env bash
# Tests for pg_template.sh, on a throwaway Postgres this script starts itself.
# A stand-in for graph-node creates one table, so no build or IPFS is needed.
#
# Needs initdb, pg_ctl, createdb, psql, curl and python3 on PATH. PGPORT picks
# the server port (default 25760).
set -euo pipefail

ROOT=$(cd "$(dirname "$0")/.." && pwd)
work=$(mktemp -d "${TMPDIR:-/tmp}/pg-template-test.XXXXXX")
export PGHOST=127.0.0.1 PGPORT=${PGPORT:-25760} PGUSER=graph PGPASSWORD=unused
export PGT_ADMIN_PORT=${PGT_ADMIN_PORT:-25761}
cleanup() {
  pg_ctl -D "$work/pg" -m immediate stop >/dev/null 2>&1 || true
  rm -rf -- "$work"
}
trap cleanup EXIT

initdb -D "$work/pg" -U graph -A trust --locale=C -E UTF8 >"$work/initdb.log"
pg_ctl -D "$work/pg" -l "$work/pg.log" -w start \
  -o "-p $PGPORT -h 127.0.0.1 -k '' -c shared_preload_libraries=pg_stat_statements" >/dev/null

cat >"$work/node" <<'EOF'
#!/usr/bin/env bash
while [ $# -gt 0 ]; do
  case $1 in --config) config=$2 ;; --admin-port) port=$2 ;; esac
  shift
done
url=$(sed -n 's/^connection = "\(.*\)"$/\1/p' "$config")
psql -X -q -v ON_ERROR_STOP=1 -d "$url" -c 'create table migrated(run text)' \
  -c 'create table __diesel_schema_migrations as select 1' || exit 1
exec python3 -I -m http.server --bind 127.0.0.1 --directory "${config%/*}" "$port"
EOF
chmod +x "$work/node"

. "$ROOT/scripts/pg_template.sh"
ok() { echo "ok   $1"; }
bad() { echo "FAIL $1" >&2; exit 1; }
databases() { pgt_sql "select count(*) from pg_database where datname like 'gn_tpl_%'"; }

first=$(pgt_ensure "$work/node")
[ "$(databases)" = 1 ] && ok "builds one template" || bad "builds one template"
[ "$(pgt_ensure "$work/node")" = "$first" ] && [ "$(databases)" = 1 ] &&
  ok "reuses it" || bad "reuses it"
[ "$(pgt_sql "select datallowconn from pg_database where datname = '$first'")" = f ] &&
  ok "accepts no connections" || bad "accepts no connections"

createdb -T "$first" run_a
pgt_sql "insert into migrated values ('a')" run_a >/dev/null
createdb -T "$first" run_b
[ "$(pgt_sql "select count(*) from migrated" run_b)" = 0 ] &&
  ok "runs do not see each other's rows" || bad "runs do not see each other's rows"

echo '# a new build' >>"$work/node"
second=$(pgt_ensure "$work/node")
[ "$second" != "$first" ] && ok "rebuilds when the binary changes" || bad "rebuilds when the binary changes"

pgt_sql "alter system set default_toast_compression = 'lz4'" >/dev/null
pgt_sql "select pg_reload_conf()" >/dev/null
sleep 0.5
third=$(pgt_ensure "$work/node")
[ "$third" != "$second" ] && ok "rebuilds when a setting changes" || bad "rebuilds when a setting changes"

sed -i 's/create table migrated/create nonsense/' "$work/node"
before=$(pgt_sql "select count(*) from pg_database")
pgt_ensure "$work/node" >/dev/null 2>&1 && bad "fails when migration fails"
[ "$(pgt_sql "select count(*) from pg_database")" = "$before" ] &&
  ok "a failed migration leaves no database" || bad "a failed migration leaves no database"

# A node that comes up without having migrated anything.
sed -i '/^psql /,/|| exit 1$/d' "$work/node"
pgt_ensure "$work/node" >/dev/null 2>&1 && bad "refuses an unmigrated database"
[ "$(pgt_sql "select count(*) from pg_database")" = "$before" ] &&
  ok "refuses an unmigrated database" || bad "refuses an unmigrated database"
echo "all pg_template tests passed"
