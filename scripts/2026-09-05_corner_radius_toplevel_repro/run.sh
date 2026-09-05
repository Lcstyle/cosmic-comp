#!/usr/bin/env bash
# Reproduction harness for the cosmic_corner_radius_toplevel_v1 radius_too_large storm.
#
# Starts its OWN nested cosmic-comp (winit backend, its own wayland socket) and points a
# deliberately badly-behaved client at it. Your live session is never touched: the client
# only ever talks to the nested instance, and the fatal protocol error kills the client,
# not your desktop.
#
#   ./run.sh                        # test the deployed /usr/local/bin/cosmic-comp
#   COSMIC_COMP=/path/to/comp ./run.sh
#
# exit 0 = RED, reproduced.  exit 1 = GREEN, not reproduced.  exit 2 = harness failure.
set -uo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
COMP="${COSMIC_COMP:-/usr/local/bin/cosmic-comp}"
LOG="$HERE/nested-comp.log"

[ -x "$COMP" ] || { echo "no compositor binary at $COMP"; exit 2; }
# pgrep matches on process name, which is the binary's basename - not necessarily
# "cosmic-comp" when testing a parked build staged under another name.
COMP_NAME="$(basename "$COMP")"
echo "== compositor under test: $COMP ($(md5sum "$COMP" | cut -c1-8)), procname=$COMP_NAME"

echo "== building reproducer =="
cargo build --release --manifest-path "$HERE/Cargo.toml" 2>&1 | tail -5 || exit 2
BIN="$HERE/target/release/corner-radius-toplevel-repro"
[ -x "$BIN" ] || { echo "build produced no binary"; exit 2; }

# The nested compositor is a Wayland client of the live session, so it must run as the
# session user. DISPLAY is deliberately stripped: with it set, winit picks its X11
# backend, which fails outright when we are not the session's X owner.
SESSION_USER="${SESSION_USER:-lcstyle}"
SESSION_PID="$(pgrep -u "$SESSION_USER" -x cosmic-panel | head -1)"
[ -n "$SESSION_PID" ] || { echo "no running session found for $SESSION_USER"; exit 2; }
eval "$(tr '\0' '\n' < "/proc/$SESSION_PID/environ" | grep -E '^(WAYLAND_DISPLAY|XDG_RUNTIME_DIR)=' | sed 's/^/export PARENT_/')"
PARENT_WL="${PARENT_WAYLAND_DISPLAY:-}"
PARENT_XRD="${PARENT_XDG_RUNTIME_DIR:-}"
[ -n "$PARENT_WL" ] && [ -n "$PARENT_XRD" ] || { echo "could not read session wayland env"; exit 2; }
echo "== session: user=$SESSION_USER WAYLAND_DISPLAY=$PARENT_WL XDG_RUNTIME_DIR=$PARENT_XRD"

if [ "${EUID:-$(id -u)}" -eq 0 ]; then
    AS_USER=(sudo -u "$SESSION_USER")
else
    AS_USER=()
fi
RUN_ENV=(env -u DISPLAY "XDG_RUNTIME_DIR=$PARENT_XRD" "WAYLAND_DISPLAY=$PARENT_WL")

echo "== starting nested cosmic-comp =="
rm -f "$LOG"
PIDS_BEFORE="$(pgrep -x "$COMP_NAME" | sort -u)"
"${AS_USER[@]}" "${RUN_ENV[@]}" COSMIC_BACKEND=winit RUST_LOG="${RUST_LOG:-info}" \
    "$COMP" >"$LOG" 2>&1 &
LAUNCHER_PID=$!

# $! is sudo, not the compositor - find the process sudo actually started, and never
# touch any cosmic-comp that was already running (that is the live session).
NESTED=""
for _ in $(seq 1 40); do
    NESTED="$(comm -13 <(echo "$PIDS_BEFORE") <(pgrep -x "$COMP_NAME" | sort -u) | head -1)"
    [ -n "$NESTED" ] && break
    sleep 0.5
done
cleanup() {
    [ -n "$NESTED" ] && kill "$NESTED" 2>/dev/null
    kill "$LAUNCHER_PID" 2>/dev/null
    wait "$LAUNCHER_PID" 2>/dev/null
}
trap cleanup EXIT
[ -n "$NESTED" ] || { echo "nested compositor never appeared:"; tail -25 "$LOG"; exit 2; }
echo "   nested compositor pid: $NESTED (session compositors left alone)"

# Ask the kernel which socket THIS pid listens on. Diffing the directory does not work:
# a stale wayland-N file from a previous run is indistinguishable from a fresh one.
SOCK=""
for _ in $(seq 1 40); do
    SOCK="$(ss -xlp 2>/dev/null | grep "pid=$NESTED," \
        | grep -oE '/run/user/[0-9]+/wayland-[0-9]+' | head -1 | xargs -r basename)"
    [ -n "$SOCK" ] && break
    kill -0 "$NESTED" 2>/dev/null || { echo "compositor exited early:"; tail -25 "$LOG"; exit 2; }
    sleep 0.5
done
[ -n "$SOCK" ] || { echo "compositor never opened a socket:"; tail -25 "$LOG"; exit 2; }
echo "   nested socket: $SOCK (pid $NESTED)"
echo

"${AS_USER[@]}" env -u DISPLAY "XDG_RUNTIME_DIR=$PARENT_XRD" "WAYLAND_DISPLAY=$SOCK" "$BIN"
RC=$?

echo
echo "== compositor-side diagnostic (what the journal would have shown) =="
grep -iE 'corner_radius|radius_too_large|app_id' "$LOG" | tail -10 || echo "   (nothing logged)"
echo
case $RC in
    0) echo "RESULT: RED - reproduced." ;;
    1) echo "RESULT: GREEN - not reproduced; theory is wrong or already guarded." ;;
    *) echo "RESULT: harness failure (rc=$RC)"; tail -15 "$LOG" ;;
esac
exit $RC
