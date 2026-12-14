# bash completion for oc
_oc_complete() {
  local cur prev words cword
  COMPREPLY=()
  cur="${COMP_WORDS[COMP_CWORD]}"
  prev="${COMP_WORDS[COMP_CWORD-1]}"

  case "$prev" in
    -m|--model)
      COMPREPLY=( $(compgen -W "$(opencode models 2>/dev/null | awk '{print $1}')" -- "$cur") )
      return 0
      ;;
    -a|--agent)
      COMPREPLY=( $(compgen -W "build plan general explore" -- "$cur") )
      return 0
      ;;
    -s|--session)
      COMPREPLY=( $(compgen -W "$(omarchy-shell yylva sessions 2>/dev/null | jq -r '.[].id' 2>/dev/null)" -- "$cur") )
      return 0
      ;;
    -f|--file)
      COMPREPLY=( $(compgen -f -- "$cur") )
      return 0
      ;;
  esac

  if [[ $cur == -* ]]; then
    COMPREPLY=( $(compgen -W "--panel --run --json -m --model -a --agent -s --session -c --continue -f --file -t --title --fork --worktree --archived --thinking --auto -h --help" -- "$cur") )
    return 0
  fi
}
complete -F _oc_complete oc