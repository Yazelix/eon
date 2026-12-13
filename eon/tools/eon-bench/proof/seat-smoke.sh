#!/usr/bin/env bash
set -euo pipefail
if [[ $# -ne 2 || -z "${EON_BENCH_PANE:-}" ]]; then
  echo 'usage: seat-smoke.sh REV ARTIFACT (inside eon-bench installed)' >&2
  exit 2
fi
bench="$(cd "$(dirname "$0")/../../.." && pwd)/bin/eon-bench"
w=$EON_BENCH_WINDOW p=$EON_BENCH_PANE out=/tmp/p/out
mime='text/plain;charset=utf-8'
trap 'exit 129' HUP
mkdir -p "$out"
cd "$out"
run() { timeout --foreground -k 0.2s 30s "$@"; }
proof() { run "$bench" proof-helper "$@"; }
seat() { proof seat "$@"; }
send() { run eon pane send "$p" --window "$w" --force --enter -- "$1"; }
red() {
  local name=$1 expected=$2 message=$3 rc=0
  shift 3
  "$@" >"$name.log" 2>&1 || rc=$?
  printf 'exit=%s\n' "$rc" >>"$name.log"
  [[ "$rc" == "$expected" && $(<"$name.log") == *"$message"* ]]
}
capture() { proof capture-wait "$1.png" "$2.png" focus.json "${@:3}" >"$1.json"; }
served() { [[ "$1" == 'sends=1 short=0' ]]; }

proof focus-pid "$EON_BENCH_PID" eon >focus.json
printf 'candidate_rev=%s\nartifact=%s\nwindow=%s\npane=%s\n' "$1" "$2" "$w" "$p" >meta.txt
run swaymsg -t get_outputs >outputs.json

echo 'Keys with modifiers'
red keys-red 1 'did not show' proof wait-pane "$w" "$p" '030   A'
send "printf '%s%s\\n' OD_ READY; od -c"
proof wait-pane "$w" "$p" OD_READY
seat key ctrl+x shift+a Return ctrl+d
proof wait-pane "$w" "$p" '030   A'
run eon pane read "$p" --window "$w" --json >keys.json

echo 'Wheel scroll'
run grim -t png wheel-before.png
send "yes SEAT''MARK | head -184; printf 'SEAT%s%40s\\033[48;2;255;0;255m%32s\\033[0m\\n' MARK '' ''; yes SEAT''MARK | head -15; printf '%s%s\\n' SCROLL_ READY"
proof wait-pane "$w" "$p" SCROLL_READY
capture wheel-base wheel-before full-body 512 ff00ff 12
red wheel-red 124 'capture predicate timed out' capture wheel-red wheel-base full-body 512 ff00ff 12
seat pointer 640,400 scroll scroll scroll
capture wheel-green wheel-base full-body 512 ff00ff 12

echo 'Clipboard serve'
printf '%s' SEATPASTE >paste.txt
red serve-red 124 'sends=0 short=0' seat serve "$mime" paste.txt 1
seat serve "$mime" paste.txt 1 -- seat key ctrl+shift+v -- wait-pane "$w" "$p" SEATPASTE >serve-green.log
served "$(<serve-green.log)"
seat key ctrl+u

echo 'Serve, >64 KiB pipe'
run head -c 1048577 /dev/zero >big.bin
run grim -t png big-base.png
seat serve "$mime" big.bin 1 -- seat key ctrl+shift+v >big-serve.log
served "$(<big-serve.log)"
capture big-green big-base full-notice-bottom 64 f5c05e 16
rm big.bin

echo 'Key repeat'
seat key x
red repeat-red 1 'did not show' proof wait-pane "$w" "$p" xxxxxxxx
seat key x -- wait-pane "$w" "$p" xxxxxxxx
run eon pane read "$p" --window "$w" --json >repeat.json
seat key ctrl+u

echo 'Pointer click, drag and primary clipboard read'
seat pointer 640,400 scroll scroll scroll
red primary-red 124 'no selection containing' seat clip-read --primary primary-red.txt SEATMARK
seat pointer 340,400 click click -- seat clip-read --primary word.txt SEATMARK
[[ $(<word.txt) == SEATMARK ]]
seat pointer 340,150 down 1200,600 up -- seat clip-read --primary drag.txt $'SEATMARK\nSEATMARK'

echo 'Regular clipboard read'
red regular-red 124 'no selection containing' seat clip-read regular-red.txt SEATCOPY
printf '%s' SEATCOPY >copy.txt
seat serve "$mime" copy.txt 1 -- seat clip-read regular.txt SEATCOPY >regular-green.log
served "$(<regular-green.log)"
seat key ctrl+shift+c
seat clip-read copied.txt SEATMARK
run cmp drag.txt copied.txt

echo 'IME commit and preedit'
red ime-red 1 'did not show' proof wait-pane "$w" "$p" SEATIME
seat ime '' SEATIME
proof wait-pane "$w" "$p" SEATIME
run eon pane read "$p" --window "$w" --json >ime.json
seat key ctrl+u
run grim -t png ime-before.png
send "printf '\\033[48;2;0;255;255m%60s\\033[0m\\n%s%s\\n' '' IME_ READY"
proof wait-pane "$w" "$p" IME_READY
capture ime-base ime-before full-bottom 512 00ffff 12
red preedit-red 124 'capture predicate timed out' capture preedit-red ime-base full-bottom 300 ffffff 12
seat ime SEATPREEDIT-SEATPREEDIT '' -- capture-wait preedit-green.png ime-base.png focus.json full-bottom 300 ffffff 12 >preedit-green.json
red preedit-pty-red 1 'did not show' seat ime SEATPREEDIT-SEATPREEDIT '' -- wait-pane "$w" "$p" SEATPREEDIT
