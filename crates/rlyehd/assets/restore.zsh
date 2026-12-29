#!/bin/zsh -f
# cthux: a restored session prints its saved output (rlyehd wrote it to
# restore.bin), then becomes what it was. The bytes went through a terminal
# once already, so they are printed without output processing.
# argv: <restore.bin> -- <program> [args…]
dump=$1; shift; [[ $1 == -- ]] && shift
if [[ -r $dump ]]; then
  /bin/stty -opost 2>/dev/null
  /bin/cat -- "$dump"
  /bin/stty opost 2>/dev/null
fi
exec "$@"
