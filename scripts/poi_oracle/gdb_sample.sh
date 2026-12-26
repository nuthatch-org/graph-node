#!/usr/bin/env bash
# PROFILE_HOOK for poi_oracle.sh: gdb_sample.sh PID RUN_DIR -> RUN_DIR/profile.txt
# Stopping the process perturbs timing, so never benchmark with this on.
SAMPLE_PID=$1 SAMPLE_OUT=$2/profile.txt exec gdb -q -batch -nx -p "$1" \
  -x "$(dirname "$0")/gdb_sample.py" >"$2/gdb.log" 2>&1
