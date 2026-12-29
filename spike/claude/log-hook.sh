#!/bin/sh
# Appends {"ts":<epoch>, "stdin":<raw JSON>} as one line to $SPIKE_LOG. Prints nothing, exits 0.
IN=$(cat | tr -d '\n')
[ -z "$IN" ] && IN=null
[ -n "$SPIKE_LOG" ] && printf '{"ts":%s,"stdin":%s}\n' "$(date +%s)" "$IN" >> "$SPIKE_LOG"
exit 0
