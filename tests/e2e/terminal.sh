#!/usr/bin/env bash
# The staged profile runs the real CLI and resolves the matching sibling TUI.
# The terminal and display are fixtures. Never start the installed daemon.
set -euo pipefail
bin=$(realpath "$1")
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp"/{home,run,config/yylva-dev,bin}
printf '%s\n' foot.desktop > "$tmp/config/yylva-dev/xdg-terminals.list"
cat > "$tmp/bin/foot" <<'STUB'
#!/usr/bin/env bash
set -euo pipefail
[[ $# == 3 && $1 == --app-id=yylva-terminal ]]
[[ $YYLVA_DEDICATED_FOOT == 1 ]]
[[ $2 == "$STAGED/libexec/yylva" && $3 == tui ]]
[[ $YYLVA_PROFILE == development ]]
[[ $WAYLAND_DISPLAY == "$BASE/run/wayland-example" ]]
[[ $XDG_RUNTIME_DIR == "$BASE/run/yylva-dev" ]]
[[ $YYLVA_RUNTIME_FILE == "$BASE/run/yylva-dev/yylva/daemon.json" ]]
[[ $PWD == "$HOME" ]]
printf '%s\n' "matched development launcher"
# The real sibling reports a non-interactive launch error with its own
# binary name. Passing --help here would only exercise the Clap parser.
if "$2" "$3" </dev/null 2>&1; then exit 1; fi
STUB
chmod 700 "$tmp/bin/foot"
env -i HOME="$tmp/home" XDG_RUNTIME_DIR="$tmp/run" XDG_CONFIG_HOME="$tmp/config" \
  PATH="$tmp/bin:/usr/bin:/bin" WAYLAND_DISPLAY=wayland-example BASE="$tmp" \
  STAGED="$(dirname "$bin")" "$bin/yylva" terminal > "$tmp/out"
grep -Fq 'matched development launcher' "$tmp/out"
grep -Fq 'yylva-tui:' "$tmp/out"
[[ ! -e "$tmp/run/yylva/daemon.json" && ! -e "$tmp/run/yylva-dev/yylva/daemon.json" ]]

# Only a dedicated Foot window should receive the terminal background controls.
# Capture the real CLI in a PTY with a private sibling instead of altering a
# developer's interactive terminal. The marker must stop at the first CLI.
cp --reflink=auto "$bin/../libexec/yylva" "$tmp/bin/yylva"
cat > "$tmp/bin/yylva-tui" <<'TUI'
#!/bin/sh
test -z "$YYLVA_DEDICATED_FOOT" || exit 1
printf 'TUI'
TUI
chmod 700 "$tmp/bin/yylva-tui"
for mode in ordinary dedicated; do
  args=()
  if [[ $mode == dedicated ]]; then args=(YYLVA_DEDICATED_FOOT=1); fi
  env -i PATH="$tmp/bin:/usr/bin:/bin" HOME="$tmp/home" "${args[@]}" \
    script -qec 'exec yylva tui' /dev/null </dev/null >"$tmp/$mode"
done
printf 'TUI' | cmp - "$tmp/ordinary"
printf '\033]10;#ffffff\033\\\033]11;[100]#000000\033\\\033]12;#ffffff\033\\TUI' |
  cmp - "$tmp/dedicated"
echo "Yylva terminal passed: dedicated class and matched CLI/TUI, isolated development state."
