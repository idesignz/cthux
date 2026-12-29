# cthux shell integration, installed as $CTHUX_HOME/bin/zdotdir/.zshenv.
# zsh reads it first because rlyehd points ZDOTDIR here. It hands ZDOTDIR
# back at once, so zsh reads the user's .zprofile, .zshrc and .zlogin from
# where it always would, and programs started here see the user's ZDOTDIR.
if [[ -n ${CTHUX_USER_ZDOTDIR-} ]]; then
  export ZDOTDIR=$CTHUX_USER_ZDOTDIR
else
  unset ZDOTDIR
fi
[[ -r ${ZDOTDIR:-$HOME}/.zshenv ]] && source "${ZDOTDIR:-$HOME}/.zshenv"
# Interactive shells of a cthux session report each command and the folder,
# and put bin/shim (cthux's `claude`) first on PATH before every prompt,
# after the user's dotfiles have had their say.
if [[ -o interactive && -n ${CTHUX_SESSION_ID-} && -n ${CTHUX_HOME-} ]]; then
  typeset -g _cthux_shim=$CTHUX_HOME/bin/shim _cthux_hook=$CTHUX_HOME/bin/cthux-hook
  _cthux_path() {
    emulate -L zsh
    path=("$_cthux_shim" "${(@)path:#${(b)_cthux_shim}}")
  }
  _cthux_precmd() {
    emulate -L zsh
    _cthux_path
    "$_cthux_hook" event shell precmd "$PWD" </dev/null 2>/dev/null
  }
  _cthux_preexec() {
    emulate -L zsh
    "$_cthux_hook" event shell preexec </dev/null 2>/dev/null
  }
  autoload -Uz add-zsh-hook
  # A restored session's command (rlyehd sets it once): run before the first
  # prompt, before the precmd report, with the user's options and aliases.
  if [[ -n ${CTHUX_RUN_ONCE-} ]]; then
    typeset -g _cthux_once=$CTHUX_RUN_ONCE
    unset CTHUX_RUN_ONCE
    _cthux_run_once() {
      add-zsh-hook -d precmd _cthux_run_once
      _cthux_path
      local c=$_cthux_once; unset _cthux_once
      eval "$c"
    }
    add-zsh-hook precmd _cthux_run_once
  fi
  add-zsh-hook precmd _cthux_precmd
  add-zsh-hook preexec _cthux_preexec
fi
