#!/bin/zsh -f
# `cthux`, installed as $CTHUX_HOME/bin/shim/cthux, which every zsh session
# has first on PATH: what an orchestrator does to its children, and the
# questions of any session to the user. It runs the program of its own
# installation: a signoff build has another one.
exec "${0:A:h:h}/cthux-hook" ask "$@"
