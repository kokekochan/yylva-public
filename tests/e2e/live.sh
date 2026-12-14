#!/usr/bin/env bash
set -euo pipefail
live="$(realpath "$(dirname "$0")/../../tools/yylva-live")"
tmp=$(mktemp -d)
export HOME="$tmp" TMUX_TMPDIR="$tmp" XDG_STATE_HOME="$tmp/state" SHELL=/bin/bash
trap 'tmux -L yylva-live kill-server 2>/dev/null || true; rm -rf "$tmp"' EXIT
mkdir -p "$HOME/Projects/yylva_" "$tmp/bin"
export PATH="$tmp/bin:$PATH"
cat > "$tmp/bin/tailscale" <<'STUB'
#!/bin/bash
[[ $1 == ssh && $2 == other && $3 == -T && $# == 4 ]] || exit 1
exec sh -c "$4"
STUB
cat > "$tmp/bin/opencode" <<'STUB'
#!/bin/bash
echo "$PWD" > "$HOME/chat-started"
exec bash
STUB
chmod +x "$tmp/bin/"*
"$live" --detach local terminal first
"$live" --detach other chat second
for _ in {1..50}; do [[ -s $HOME/chat-started ]] && break; sleep .05; done
[[ $(cat "$HOME/chat-started") == "$HOME/Projects/yylva_" ]]
sessions=$("$live" other list)
[[ $sessions == *'first  clients=0'* && $sessions == *'second  clients=0'* ]]
if "$live" --detach local terminal first 2>/dev/null; then exit 1; fi
if "$live" --detach other chat 'x;exit' 2>/dev/null; then exit 1; fi
if "$live" --detach -oProxyCommand=bad terminal 2>/dev/null; then exit 1; fi
