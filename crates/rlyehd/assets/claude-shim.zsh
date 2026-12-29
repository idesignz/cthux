#!/bin/zsh -f
# cthux's `claude`, installed as $CTHUX_HOME/bin/shim/claude, which every
# zsh session keeps first on PATH (see zshenv.zsh). Typed by hand, claude
# runs named after its session, with cthux's hooks, so its card follows it,
# and with the text on who decides for it. Anything else runs the real
# claude unchanged.

# Of an outer session, when this one runs inside it.
unset CTHUX_TOLD

# The real claude: the first on PATH outside this script's own folder and
# any other cthux's shim folder (`shim` beside a `zdotdir/.zshenv`, as when
# a test or dev rlyehd runs inside a cthux session): two shims would exec
# each other forever. Empty PATH entries are skipped.
self=${0:A:h}
real=
for dir in $path; do
  [[ ${dir:A} == "$self" ]] && continue
  [[ ${dir:A:t} == shim && -f ${dir:A:h}/zdotdir/.zshenv ]] && continue
  if [[ -f $dir/claude && -x $dir/claude ]]; then
    real=$dir/claude
    break
  fi
done
if [[ -z $real ]]; then
  print -ru2 -- "cthux: no claude found on PATH"
  exit 127
fi

# As it is: outside a cthux session, run by Claude's own tools, a
# subcommand (`claude mcp list`), or a one-off answer (`claude -p …`).
# A first argument of lowercase letters and dashes is a subcommand; so is
# a one-word lowercase prompt (`claude hello`), which thus runs untracked.
unwrapped() {
  [[ -z ${CTHUX_SESSION_ID-} || -z ${CTHUX_HOME-} ]] && return 0
  (( ${+CLAUDECODE} )) && return 0
  [[ $1 == [a-z]* && $1 != *[^a-z-]* ]] && return 0
  local arg
  for arg in "$@"; do
    case $arg in
      (--) return 1 ;;
      (-p|--print|-v|--version|-h|--help|--bg|--background) return 0 ;;
    esac
  done
  return 1
}
unwrapped "$@" && exec "$real" "$@"

# Whether the real claude knows `--system-prompt-snapshot`, by its help:
# `knows` becomes yes, no, or unknown when the help fails or takes longer
# than 10 s. Only a yes is kept, until that claude changes: one that is a
# script may stay the same when the claude it runs is updated.
ask_snapshot() {
  setopt local_options local_traps
  zmodload zsh/zselect
  zmodload -F zsh/stat b:zstat
  local kept=$CTHUX_HOME/bin/claude-flags out=$CTHUX_HOME/bin/claude-help.$$ mtime pid=
  zstat -A mtime +mtime -- "$real"
  local yes=${real:A}:$mtime:yes
  knows=yes
  [[ -r $kept && "$(<$kept)" == "$yes" ]] && return
  trap '[[ -n $pid ]] && kill -KILL $pid; /bin/rm -f "$out"; exit 130' HUP INT TERM
  "$real" --help </dev/null >"$out" &
  pid=$!
  local -F SECONDS=0
  while (( SECONDS < 10 )) && kill -0 $pid; do zselect -t 2; done
  kill -KILL $pid
  if ! wait $pid; then
    knows=unknown
  elif [[ "$(<$out)" != *--system-prompt-snapshot* ]]; then
    knows=no
  else
    print -r -- "$yes" >"$out" && /bin/mv -f "$out" "$kept"
  fi
  /bin/rm -f "$out"
}
"$CTHUX_HOME/bin/cthux-hook" started claude </dev/null 2>/dev/null
knows= key= text=
ask_snapshot 2>/dev/null

# Who decides for the session, as rlyehd wrote it: a line for cthux, which
# the hooks report back in CTHUX_TOLD, then the text for claude. An old
# claude can't be given it: then `old` is reported, or `unknown`.
file=$CTHUX_HOME/sessions/$CTHUX_SESSION_ID/authority.txt
if [[ -r $file ]]; then
  case $knows in
    (yes)
      text=$(<$file)
      key=${text%%$'\n'*} text=${text#*$'\n'} ;;
    (no) key=old ;;
    (*) key=unknown ;;
  esac
fi
export CTHUX_TOLD=$key

# The session's name wins over one given here, and cthux's settings file
# is passed once (the launch script passes both too); other settings stay.
# A text of the user's own for the system prompt follows cthux's: claude
# takes only one. After `--` it is all prompt.
own=$CTHUX_HOME/bin/claude-settings.json
ours() { [[ -n $1 && ${1:A} == "${own:A}" ]] }
rest=() mine=
for (( i = 1; i <= $#; i++ )); do
  case $argv[i] in
    (--) rest+=("${(@)argv[i,-1]}"); break ;;
    (--name|-n) (( i++ )) ;;
    (--name=*) ;;
    (--settings)
      ours "$argv[i+1]" || rest+=("${(@)argv[i,i+1]}")
      (( i++ )) ;;
    (--settings=*) ours "${argv[i]#--settings=}" || rest+=("$argv[i]") ;;
    (--append-system-prompt)
      if [[ -n $text ]]; then mine=$argv[i+1]; else rest+=("${(@)argv[i,i+1]}"); fi
      (( i++ )) ;;
    (--append-system-prompt=*)
      if [[ -n $text ]]; then mine=${argv[i]#*=}; else rest+=("$argv[i]"); fi ;;
    (--system-prompt-snapshot)
      [[ $knows == yes ]] || rest+=("${(@)argv[i,i+1]}")
      (( i++ )) ;;
    (--system-prompt-snapshot=*) [[ $knows == yes ]] || rest+=("$argv[i]") ;;
    (*) rest+=("$argv[i]") ;;
  esac
done
# Without a snapshot: a resumed claude would keep the text recorded at its
# first start, whoever decides now.
told=()
[[ $knows == yes ]] && told=(--system-prompt-snapshot off)
[[ -n $mine ]] && text+=$'\n\n'$mine
[[ -n $text ]] && told+=(--append-system-prompt "$text")
exec "$real" --name "$CTHUX_NAME" --settings "$own" "${told[@]}" "${rest[@]}"
