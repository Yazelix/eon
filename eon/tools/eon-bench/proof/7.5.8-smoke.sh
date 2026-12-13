#!/usr/bin/env bash
set -euo pipefail
if [[ $# -lt 2 || -z "${EON_BENCH_WINDOW:-}" || -z "${EON_BENCH_PANE:-}" ]]; then
  echo "usage: 7.5.8-smoke.sh REV ARTIFACT (requires EON_BENCH_WINDOW and EON_BENCH_PANE)" >&2
  exit 2
fi
rev=$1 artifact=$2 w=$EON_BENCH_WINDOW p=$EON_BENCH_PANE
bench="$(cd "$(dirname "$0")/../../.." && pwd)/bin/eon-bench"
out=/tmp/p/out
log="$out/transcript.txt"
mkdir -p "$out"
trap 'exit 129' HUP
run() { timeout --foreground -k 0.2s 10s "$@"; }
expect() {
  if [[ "$1" != *"$2"* ]]; then
    echo "expected $3 ($2) in: $1" >&2
    exit 1
  fi
}
printf 'candidate_rev=%s\nartifact=%s\nwindow=%s\npane=%s\n' \
  "$rev" "$artifact" "$w" "$p" >"$out/meta.txt"
session_json=$(run eon session --window "$w" --json)
printf '%s\n' "$session_json" >"$log"
expect "$session_json" '"active_tab":"t1"' "initial active tab"
expect "$session_json" "\"selected_pane\":\"$p\"" "initial selected pane"
run grim -t png "$out/base-t1.png"
tab_json=$(run eon tab create --window "$w" --dir "$HOME" --no-focus --json)
printf '%s\n' "$tab_json" >>"$log"
expect "$tab_json" '"created":{"tab":"t2","pane":"p2"}' "created tab/pane"
expect "$tab_json" '"active_tab":"t1"' "t1 stays active after --no-focus"
t1_slice="${tab_json#*\"id\":\"t1\"}"
t1_slice="${t1_slice%%\"id\":\"t2\"*}"
expect "$t1_slice" "\"selected_pane\":\"$p\"" "handed-off pane stays selected in t1"
switch_json=$(run eon tab switch t2 --window "$w" --json)
printf '%s\n' "$switch_json" >>"$log"
expect "$switch_json" '"active_tab":"t2"' "t2 active after switch"
t2_slice="${switch_json#*\"id\":\"t2\"}"
expect "$t2_slice" '"selected_pane":"p2"' "p2 selected in t2"
ref_rc=0
refuse=$(run eon focus t1 --window "$w" --json 2>&1) || ref_rc=$?
printf 'focus_t1_rc=%s %s\n' "$ref_rc" "$refuse" >>"$log"
[[ "$ref_rc" -eq 2 ]] || { echo "expected focus t1 exit 2, got $ref_rc" >&2; exit 1; }
expect "$refuse" 'eon tab switch t1' "focus t1 refusal guidance"
timeout --foreground -k 0.2s 12s "$bench" proof-helper wait-pane "$w" p2 'EON-proof>'
run eon pane send p2 --window "$w" --enter --json -- \
  "printf '\\033[48;2;255;0;255m%60s\\033[0m\\n' '' '' '' '' '' ''" >>"$log"
timeout --foreground -k 0.2s 15s \
  "$bench" proof-helper capture-wait "$out/7.5.8-smoke-t2.png" "$out/base-t1.png" >>"$log"
