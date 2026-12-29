# The user's `claude` alias or function applies, and reaches cthux's shim
# first on PATH; named and hooked here too, in case it bypasses the shim.
# (PATH, not $path: the user's options, ksh_arrays say, are in force here.)
PATH="$CTHUX_HOME/bin/shim:$PATH"
# The first prompt, once: nothing started from here may see it.
# (Not named `prompt`: in zsh that is another name for PS1.)
first=${CTHUX_PROMPT-}; unset CTHUX_PROMPT
# For cthux's hooks: the shim replaces it. It stays when an alias or function
# names claude by its path, and so nobody passed the text on who decides.
export CTHUX_TOLD=past-shim
if [[ -n ${CTHUX_RESUME-} ]]; then
  resume=$CTHUX_RESUME; unset CTHUX_RESUME
  claude --resume "$resume" --name "$CTHUX_NAME" --settings "$CTHUX_HOME/bin/claude-settings.json"
elif [[ -n $first ]]; then
  claude --name "$CTHUX_NAME" --settings "$CTHUX_HOME/bin/claude-settings.json" -- "$first"
else
  claude --name "$CTHUX_NAME" --settings "$CTHUX_HOME/bin/claude-settings.json"
fi
rc=$?
unset CTHUX_TOLD
(( rc == 0 )) && exit 0            # clean /exit -> holder exits -> node removed
print -r -- "[cthux] claude exited with code $rc, you're in a shell now"
sh=${CTHUX_SHELL:-${SHELL:-/bin/zsh}}
# A zsh gets cthux's integration; any other shell keeps the user's ZDOTDIR.
[[ ${sh:t} == zsh ]] && export ZDOTDIR="$CTHUX_HOME/bin/zdotdir"
exec "$sh" -l -i                   # crash -> node stays, drops to shell
