#!/usr/bin/env bash
set -euo pipefail
umask 077
out=$1
mkdir -p "$out"
# Independent windows append 89 bytes through the terminal management socket.
root=$(mktemp -d /tmp/dXXXXXX)
window=
phase=prepare
attempted=0
eon() { "$CARGO_TARGET_DIR/debug/eon" "$@"; }
cleanup() {
    local result=$?
    trap - EXIT
    if ((attempted)); then
        eon window stop "${window:-all}" --json >"$out/stop.json" 2>"$out/stop.stderr" || {
            if ((result == 0)); then result=1; fi
        }
    fi
    if [[ -d "$root/state/eon/logs" ]]; then cp -R "$root/state/eon/logs" "$out/logs"; fi
    if [[ -d "$root/w" ]]; then
        for launch_log in "$root"/w/*/launch.log; do
            if [[ -f "$launch_log" ]]; then cp "$launch_log" "$out/launch.log"; fi
        done
    fi
    printf 'phase=%s exit=%s\n' "$phase" "$result" | tee -a "$out/direct-close.txt"
    rm -rf -- "$root"
    exit "$result"
}
trap cleanup EXIT

export CARGO_HOME="${CARGO_HOME:-$HOME/.cargo}"
export HOME="$root/home" XDG_CONFIG_HOME="$root/home/.config" XDG_STATE_HOME="$root/state"
export XDG_CACHE_HOME="$root/cache" XDG_DATA_HOME="$root/data"
export EON_CONFIG_HOME="$root/config" EON_RUNTIME_DIR="$root" XDG_RUNTIME_DIR="$root"
export EON_ORBIT="$CARGO_TARGET_DIR/debug/yazelix-orbit"
export EON_VENUS_RUNE_PREVIEW="$root/venus-rune-candidate" TERMINFO_DIRS="$root/ti"
unset EON_WINDOW_RUNTIME_DIR EON_TERMINAL EON_TAB EON_LAUNCH_FACTS
mkdir -p "$HOME" "$EON_CONFIG_HOME" "$root/work"
printf '[shell]\ncommand = ["/bin/sh", "-i"]\n' >"$EON_CONFIG_HOME/config.toml"
sed 's/use=xterm-256color,/pairs#0x7fff,/' orbit/terminfo/eon-darwin.terminfo >"$root/eon.terminfo"
tic -x -o "$TERMINFO_DIRS" "$root/eon.terminfo"
if [[ -d "$TERMINFO_DIRS/e" && ! -e "$TERMINFO_DIRS/65" ]]; then ln -s e "$TERMINFO_DIRS/65"; fi

# Reuse the test executable built by the native suite. The JSON artifact avoids guessing its hash.
driver=$(cargo test --locked -p yazelix-venus --features candidate-rune \
    --test appkit_event_driver --no-run --message-format=json |
    jq -er 'select(.reason == "compiler-artifact" and .target.name == "appkit_event_driver" and .executable != null) | .executable')
"$driver" --stage-direct-close "$root"
printf '#!/bin/sh\nexport EON_APPKIT_DIRECT_CLOSE_DIR="%s"\nexec "%s" "$@"\n' \
    "$root" "$root/Worker.app/Contents/MacOS/appkit_event_driver-direct-close" >"$EON_VENUS_RUNE_PREVIEW"
chmod 700 "$EON_VENUS_RUNE_PREVIEW"

wait_for() {
    local deadline=$((SECONDS + 45))
    until "$@"; do
        if ((SECONDS >= deadline)); then printf 'timed out: %s\n' "$*" >&2; return 1; fi
        sleep 1
    done
}
log_exists() {
    local files=("$XDG_STATE_HOME"/eon/logs/*.log)
    if [[ ${#files[@]} == 1 && -f "${files[0]}" ]]; then log=${files[0]}; else return 1; fi
}
worker_pid() { awk '/Eon Desktop started: pid [0-9]+$/ { pid=$NF } END { print pid }' "$log"; }
worker_ready() {
    local pid
    pid=$(worker_pid)
    [[ $pid =~ ^[1-9][0-9]*$ && $pid != "$1" && -s "$root/ready.$pid" ]] &&
        kill -0 "$pid" 2>/dev/null
}
parent_pid() { /bin/ps -o ppid= -p "$1" | tr -d '[:space:]'; }
session() { eon session --window "$window" --json >"$1"; }
ids() { jq -ce '[.tabs[].panes[].terminal] | select(length > 0 and all(.[]; type == "string" and length > 0)) | sort' "$1"; }
note() { printf '%s\n' "$1" | tee -a "$out/direct-close.txt"; }

phase=launch
attempted=1
window=$(eon window new --no-anima --rune-preview --dir "$root/work")
[[ $window =~ ^[0-9a-f]{8}$ ]]
wait_for log_exists
wait_for worker_ready 0
first=$(worker_pid)
supervisor=$(awk '/supervisor started:.* pid [0-9]+$/ { print $NF; exit }' "$log")
[[ $supervisor =~ ^[1-9][0-9]*$ && $(parent_pid "$first") == "$supervisor" ]]
session "$out/before.json"
jq -e '.running.this.client == "rune-preview"' "$out/before.json" >/dev/null
before=$(ids "$out/before.json")
pane=$(jq -er '.tabs[0].panes[0].id' "$out/before.json")
note "window=$window supervisor=$supervisor worker_before=$first window_number=$(cat "$root/ready.$first") terminals_before=$before"

phase=direct-close
closed() {
    session "$out/detached.json" && [[ -s "$root/closed.$first" ]] &&
        ! kill -0 "$first" 2>/dev/null && grep -Fq 'Eon Desktop exited: exit status: 0' "$log"
}
touch "$root/close.$first"
wait_for closed
kill -0 "$supervisor"
detached=$(ids "$out/detached.json")
[[ $before == "$detached" ]]
note "stimulus=$(cat "$root/closed.$first") worker_exit=0 supervisor_alive=$supervisor terminals_detached=$detached"

phase=reattach
eon window attach "$window"
wait_for worker_ready "$first"
second=$(worker_pid)
[[ $(parent_pid "$second") == "$supervisor" ]]
session "$out/after.json"
after=$(ids "$out/after.json")
[[ $before == "$after" ]]
note "supervisor=$supervisor worker_after=$second window_number=$(cat "$root/ready.$second") terminals_after=$after"

phase=round-trip
round_trip() {
    eon pane read --window "$window" "$pane" --json >"$out/round-trip.json" &&
        jq -e '.text | contains("eon_direct_close_roundtrip")' "$out/round-trip.json" >/dev/null
}
eon pane send --window "$window" "$pane" --enter --force -- "printf '%s%s\\n' eon_direct_ close_roundtrip"
wait_for round_trip
note 'terminal_round_trip=eon_direct_close_roundtrip'
phase=complete
