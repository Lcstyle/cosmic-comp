#!/usr/bin/env bash
# Read the post-suspend repaint instrumentation added in 18b41d11.
#
# resume() logs one line per output every time it runs. The structured fields are
# invisible in journalctl's default format, hence this wrapper.
#
#   repairing=true   the surface was marked suspended, so we cleared the damage
#                    history (reset_buffer_ages) and forced a redraw
#   repairing=false  the surface was never marked suspended - either this is the
#                    initial hand-off at session start (expected, 4 lines per
#                    compositor), or suspend() did not run when it should have
#                    (NOT expected after a real S3 cycle - that would mean the
#                    repair has never fired)
#
# Usage:  ./resume-repair-log.sh            # this boot
#         ./resume-repair-log.sh -b -1      # previous boot (any journalctl args)
set -uo pipefail

command -v jq >/dev/null || { echo "needs jq"; exit 2; }
ARGS=("$@"); [ ${#ARGS[@]} -eq 0 ] && ARGS=(-b)

echo "  TIME             OUTPUT      REPAIRING"
journalctl "${ARGS[@]}" _COMM=cosmic-comp -o json --no-pager 2>/dev/null \
  | jq -r 'select(.MESSAGE | test("resume:"))
           | "  \((.__REALTIME_TIMESTAMP|tonumber/1000000|strftime("%m-%d %H:%M:%S")))  \(.F_OUTPUT // "?" | gsub("\"";"") | .[0:10] | . + (" " * (10 - length)))  \(.F_REPAIRING)"'

echo
echo "  suspend/resume cycles for comparison:"
journalctl "${ARGS[@]}" --no-pager 2>/dev/null \
  | grep -E 'PM: suspend (entry|exit)' | tail -8 | sed 's/^/    /' | cut -c1-62
