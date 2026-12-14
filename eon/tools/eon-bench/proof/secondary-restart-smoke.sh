#!/usr/bin/env bash
set -euo pipefail
if [[ $# -lt 2 || -z "${EON_BENCH_WINDOW:-}" || -z "${EON_BENCH_PANE:-}" ]]; then
  echo "usage: secondary-restart-smoke.sh REV ARTIFACT" >&2
  exit 2
fi
rev=$1 eon=$2 w=$EON_BENCH_WINDOW out=/tmp/p/out
umask 077
mkdir -p "$out"
# shellcheck disable=SC2034
SEC_OUT="$out"
# shellcheck disable=SC1091
source "$(cd "$(dirname "$0")" && pwd)/lib.sh"
trap 'sec_cleanup_all' EXIT
trap 'exit 129' HUP
srun() { sec_env s1 timeout --foreground -k 0.2s 10s "$eon" "$@"; }
printf 'candidate_rev=%s\nartifact=%s\nwindow=%s\n' "$rev" "$eon" "$w" >"$out/meta.txt"
timeout --foreground -k 0.2s 5s swaymsg -t get_outputs -r >"$out/outputs.json"
timeout --foreground -k 0.2s 10s "$eon" session --window "$w" --json >"$out/primary-before.json"
timeout --foreground -k 0.2s 10s "$eon" session ls --window "$w" --json >"$out/primary-ls-before.json"
sec_init s1
sec_start s1 "$eon" --dir /tmp/p/s1/h --no-anima
sec_ready s1 >"$out/s1-ready-1.json"
srun session new --name dup --json >"$out/s1-new-a.json"
srun session new --name dup --no-focus --json >"$out/s1-new-b.json"
fx_rec s1-dup-refusal-1 s1 session switch name:dup --json
srun session ls --json >"$out/s1-ls-refusal-1.json"
srun session rename s2 renamed-one --json >"$out/s1-rename-1.json"
srun session ls --json >"$out/s1-ls-1.json"
srun session new --name dup --no-focus --json >"$out/s1-new-c.json"
fx_rec s1-dup-refusal-2 s1 session switch name:dup --json
srun session ls --json >"$out/s1-ls-refusal-2.json"
pa=$("$SEC_BENCH" proof-helper secondary-id "$out/s1-new-a.json")
pb=$("$SEC_BENCH" proof-helper secondary-id "$out/s1-new-b.json")
[[ "$pa" != "$pb" ]]
srun session rename "$pa" renamed-persist --json >"$out/s1-rename-2.json"
srun session ls --json >"$out/s1-ls-2.json"
sec_stop s1
srun window ls --json >"$out/s1-win-offline.json"
srun session registry --json >"$out/s1-reg-offline.json"
sec_start s1 "$eon" --dir /tmp/p/s1/h --no-anima
sec_ready s1 >"$out/s1-ready-2.json"
srun session registry --json >"$out/s1-reg-after.json"
sec_stop s1
timeout --foreground -k 0.2s 10s "$eon" session --window "$w" --json >"$out/primary-after.json"
timeout --foreground -k 0.2s 10s "$eon" session ls --window "$w" --json >"$out/primary-ls-after.json"
"$SEC_BENCH" proof-helper check-restart "$out" "$w"
