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
