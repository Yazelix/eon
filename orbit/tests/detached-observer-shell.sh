# shellcheck shell=bash
# Keep the gate open read-write on one descriptor across releases so the reader
# never closes between gates (avoiding EOF/reopen BrokenPipe races).
exec 3<>"$ORBIT_TITLE_GATE"
printf '%s\n' "$$" > "$ORBIT_PID_FILE"
IFS= read -r _ <&3 || exit 41
printf '\033]0;DETACHED ONE\007\n'
IFS= read -r _ <&3 || exit 41
printf '\033]0;DETACHED TWO\007\n'
IFS= read -r _ <&3 || exit 41
exec 3<&-
# Opens a synchronized update and stays quiet, so only the watchdog ends it.
printf '\033[?2026h\033]0;DETACHED HELD\007'
IFS= read -r -n 1 input
test "$input" = x || exit 42
exit 7
