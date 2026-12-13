#!/usr/bin/env bash
SEC_ROOTS=()
declare -A SEC_PID=() SEC_STOP_SEQ=()
SEC_TOKEN=$(</proc/sys/kernel/random/uuid)
SEC_BENCH="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)/bin/eon-bench"
SEC_UNSET=(-u EON_WINDOW_RUNTIME_DIR -u EON_WINDOW -u EON_SESSION -u EON_TAB -u EON_PANE -u EON_TERMINAL)
sec_require() {
  if [[ -z "${1:-}" || " ${SEC_ROOTS[*]:-} " != *" $1 "* ]]; then
    echo "sec: unregistered root: ${1:-}" >&2
    return 2
  fi
  "$SEC_BENCH" proof-helper secondary-check "/tmp/p/$1" "$SEC_TOKEN" || return $?
}
sec_init() {
  "$SEC_BENCH" proof-helper secondary-init "$1" "$SEC_TOKEN" || return $?
  SEC_ROOTS+=("$1")
  SEC_STOP_SEQ[$1]=0
}
sec_env() {
  sec_require "$1" || return $?
  local b="/tmp/p/$1"
  env "${SEC_UNSET[@]}" EON_RUNTIME_DIR="$b/r" EON_CONFIG_HOME="$b/c" XDG_STATE_HOME="$b/s" HOME="$b/h" "${@:2}"
}
sec_start() {
  sec_require "$1" || return $?
  local b="/tmp/p/$1"
  rm -f "$b/start" "$b/ready"
  printf '%s\n' "$2" >"$b/eon"
  env "${SEC_UNSET[@]}" EON_RUNTIME_DIR="$b/r" EON_CONFIG_HOME="$b/c" XDG_STATE_HOME="$b/s" HOME="$b/h" "${@:2}" >"$b/eon.log" 2>&1 &
  SEC_PID[$1]=$!
  printf '%s\n' "${SEC_PID[$1]}" >"$b/pid"
}
sec_ready() {
  sec_env "$1" "$SEC_BENCH" proof-helper secondary-ready "/tmp/p/$1" "$SEC_TOKEN" "${@:2}"
}
sec_stop() {
  [[ $# -ge 1 ]] || return 2
  local n b p k dest exit_file rc
  for n in "$@"; do
    [[ -n "${n:-}" && " ${SEC_ROOTS[*]:-} " == *" $n "* && -n "${SEC_PID[$n]:-}" ]] || return 2
    b="/tmp/p/$n"
    p="${SEC_PID[$n]}"
    k=$(( SEC_STOP_SEQ[$n] + 1 ))
    SEC_STOP_SEQ[$n]=$k
    dest="${SEC_OUT:-$b}"
    exit_file="$dest/$n-exit-$k.txt"
    env "${SEC_UNSET[@]}" EON_RUNTIME_DIR="$b/r" EON_CONFIG_HOME="$b/c" XDG_STATE_HOME="$b/s" HOME="$b/h" "$SEC_BENCH" proof-helper secondary-stop "$b" "$SEC_TOKEN" "$p" "$dest/$n-stop-$k.json" "$exit_file" || return $?
    rc=0
    wait "$p" || rc=$?
    printf 'wait_status=%s\n' "$rc" >>"$exit_file"
    (( rc == 0 )) || return "$rc"
    unset "SEC_PID[$n]"
    rm -f "$b/pid" "$b/start" "$b/ready"
  done
}
sec_cleanup_all() {
  local n p
  for n in "${SEC_ROOTS[@]:-}"; do
    p="${SEC_PID[$n]:-}"
    [[ -n "$p" ]] || continue
    env "${SEC_UNSET[@]}" EON_RUNTIME_DIR="/tmp/p/$n/r" EON_CONFIG_HOME="/tmp/p/$n/c" XDG_STATE_HOME="/tmp/p/$n/s" HOME="/tmp/p/$n/h" "$SEC_BENCH" proof-helper secondary-stop "/tmp/p/$n" "$SEC_TOKEN" "$p" --best-effort >/dev/null 2>&1 || true
    unset "SEC_PID[$n]"
    rm -f "/tmp/p/$n/pid" "/tmp/p/$n/start" "/tmp/p/$n/ready"
  done
}
# Registry fixtures (7.1.2-RC, I2): run `$BENCH/share/eon-bench/proof/lib.sh rc|i2 REV EON`
# as the `eon-bench installed` driver. Only `rc` and `i2` are entry points.
fx() { "$SEC_BENCH" proof-helper "$@"; }
fx_begin() {
  set -euo pipefail
  umask 077
  rev=$1 eon=$2 out=/tmp/p/out SEC_OUT=/tmp/p/out
  fx fx-harness
  trap 'sec_cleanup_all' EXIT
  trap 'exit 129' HUP
  printf 'candidate_rev=%s\nartifact=%s\n' "$rev" "$eon" | tee "$out/meta.txt"
}
# NAME ROOT ARGS...: hard-links fresh mktemp files to NAME.json and NAME.rc (70 if
# either name exists as any entry; `ln -T` never opens it), then records one
# bounded candidate call through the temp names.
fx_rec() {
  local name=$1 root=$2 rc=0 json code
  shift 2
  json=$(mktemp "$out/.json.XXXXXX") && ln -T "$json" "$out/$name.json" || return 70
  code=$(mktemp "$out/.rc.XXXXXX") && ln -T "$code" "$out/$name.rc" || return 70
  sec_env "$root" timeout --foreground -k 0.2s 20s "$eon" "$@" >"$json" || rc=$?
  printf '%s\n' "$rc" >"$code"
  rm -f "$json" "$code"
  printf '%s: exit %s\n' "$name" "$rc"
}
fx_rc() {
  fx_begin "$@"
  sec_init s1
  fx registry-seed s1 "$SEC_TOKEN"
  fx_rec rc-list s1 session registry --json
  fx_rec rc-one s1 session registry ps-0123456789abcdef0123456789abcdef0000000000000001 --json
  fx check-registry rc s1 "$SEC_TOKEN"
  echo "check-registry rc: pass"
}
fx_i2() {
  local i pids=()
  fx_begin "$@"
  sec_init s1
  sec_start s1 "$eon" --dir /tmp/p/s1/h --no-anima
  sec_ready s1 >"$out/s1-ready-1.json"
  fx_rec i2-before s1 session registry --json
  for i in {1..8}; do
    fx_rec "conc-$i" s1 session new --name "conc-$i" --no-focus --json &
    pids+=("$!")
  done
  for i in "${pids[@]}"; do wait "$i"; done
  fx_rec i2-after s1 session registry --json
  sec_stop s1
  fx check-registry i2
  echo "check-registry i2: pass"
}
if [[ ${BASH_SOURCE[0]} == "$0" ]]; then
  case ${1-} in
    rc | i2) "fx_$1" "${@:2}" ;;
    *)
      echo "usage: lib.sh rc|i2 REV EON" >&2
      exit 2
      ;;
  esac
fi
