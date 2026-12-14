#!/usr/bin/env bash
# Requires built debug binaries and npm ci in the Rozenregen checkout.
set -euo pipefail
umask 077
root=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)
repo=${ROZENREGEN_DIR:-"$root/../Rozenregen"}
bin="$root/target/debug"
[[ -f "$repo/server.mjs" ]] || { echo "Set ROZENREGEN_DIR to a Rozenregen checkout" >&2; exit 1; }
[[ -x "$bin/yylva-d" && -x "$bin/yylva" ]] || { echo "Build workspace binaries first" >&2; exit 1; }
tmp=$(mktemp -d)
daemon=
fixture=
watcher=
terminal=
cleanup() {
  for pid in "$terminal" "$watcher" "$daemon" "$fixture"; do
    if [[ -n "$pid" ]]; then
      kill "$pid" 2>/dev/null || true
      wait "$pid" 2>/dev/null || true
    fi
  done
  rm -rf "$tmp"
}
trap cleanup EXIT
mkdir "$tmp"/{home,runtime,state,cache,config,data}
isolated=(env -i PATH="$PATH" HOME="$tmp/home" TMPDIR="$tmp"
  XDG_RUNTIME_DIR="$tmp/runtime" XDG_STATE_HOME="$tmp/state" XDG_CACHE_HOME="$tmp/cache"
  XDG_DATA_HOME="$tmp/data" XDG_CONFIG_HOME="$tmp/config"
  OPENCODE_SERVICE_FILE="$tmp/absent" YYLVA_SUPERVISE_OPENCODE=0)
wait_ready() {
  for _ in {1..150}; do
    [[ -s "$1" ]] && return
    kill -0 "$2" || break
    sleep 0.1
  done
  echo "Timed out waiting for $1" >&2
  exit 1
}
start_daemon() {
  "${isolated[@]}" "$@" "$bin/yylva-d" >>"$tmp/daemon.log" 2>&1 &
  daemon=$!
  wait_ready "$tmp/runtime/yylva/daemon.json" "$daemon"
}
cli() {
  local rc=0
  "${isolated[@]}" timeout 15 "$bin/yylva" "$@" --json >"$tmp/out" 2>"$tmp/err" || rc=$?
  if grep -Fq -f "$tmp/reader" -f "$tmp/limited" "$tmp/out" "$tmp/err" "$tmp/daemon.log"; then
    echo "Scoped token leaked" >&2
    exit 1
  fi
  return "$rc"
}
expect_error() {
  local expected=$1 rc=0
  shift
  cli ratchet "$@" || rc=$?
  if [[ $rc -eq 0 || $rc -ge 124 ]] || ! grep -Fq "$expected" "$tmp/err"; then
    echo "Expected '$expected' from ratchet $*" >&2
    exit 1
  fi
}
healthy() {
  cli status
  jq -e '.status == "ok" and .database == "ok" and .backend == "none"' "$tmp/out" >/dev/null
}

"${isolated[@]}" node "$root/tests/e2e/ratchet-fixture.mjs" "$repo" "$tmp" &
fixture=$!
wait_ready "$tmp/ready" "$fixture"
url=$(jq -er .remoteUrl "$tmp/ready")
id=$(jq -er .run_id "$tmp/ready")
cp "$tmp/reader" "$tmp/token"
start_daemon YYLVA_RATCHET_URL="$url" YYLVA_RATCHET_TOKEN_FILE="$tmp/token"
healthy
cli ratchet status
jq -e --arg id "$id" '.active_runs[0].run_id == $id' "$tmp/out" >/dev/null
cli ratchet runs
jq -e --arg id "$id" '.runs[0] | .run_id == $id and .status == "running"' "$tmp/out" >/dev/null
cli ratchet show "$id"
jq -e --arg id "$id" '.run | .run_id == $id and .status == "running"' "$tmp/out" >/dev/null
cli ratchet decisions
jq -e '.commands[0].action == "stop" and .workflows == []' "$tmp/out" >/dev/null
# Exercise actual keyboard dispatch, raw mode and daemon requests in a Linux PTY.
# Wait for observable screen changes instead of relying on startup speed.
screen_has() {
  for _ in {1..100}; do
    if grep -Fq "$1" "$tmp/screen"; then return; fi
    kill -0 "$terminal" || break
    sleep 0.05
  done
  echo "Missing terminal output: $1" >&2
  exit 1
}
mkfifo "$tmp/keys"
exec 3<>"$tmp/keys"
"${isolated[@]}" TERM=xterm-256color TUI="$bin/yylva-tui" timeout 25 script -qec   'stty cols 160 rows 36; exec "$TUI" --dashboard' /dev/null <&3 3>&- >"$tmp/screen" &
terminal=$!
screen_has 'protocol'
printf '6' >&3
screen_has 'Offline'
printf '\r' >&3
screen_has 'Chat'
printf 'd' >&3
screen_has 'Approval'
printf 'q' >&3
wait "$terminal"
terminal=
exec 3>&-
echo "Ratchet terminal passed: recent runs, detail and pending approval"

cli ratchet watch "$id" --once
jq -e --arg id "$id" 'any(.events[]; .run_id == $id and .event_type == "run_started")' "$tmp/out" >/dev/null
cursor=$(jq -er '.last_event_id | select(. > 0)' "$tmp/out")
cli ratchet watch "$id" --once --after "$cursor"
jq -e --argjson cursor "$cursor" '.events == [] and .last_event_id == $cursor' "$tmp/out" >/dev/null

# Observe the terminal event from a live watch. Only the fixture owner stops the run.
"${isolated[@]}" timeout 15 "$bin/yylva" ratchet watch "$id" --json >"$tmp/follow" &
watcher=$!
wait_ready "$tmp/follow" "$watcher"
kill -USR2 "$fixture"
wait "$watcher"
watcher=
jq -es '[.[].events[]] as $rows |
  ($rows | any(.event_type == "run_aborted")) and
  (($rows | map(.id)) == ($rows | map(.id) | unique))' "$tmp/follow" >/dev/null
cli ratchet show "$id"
jq -e '.run.status == "aborted"' "$tmp/out" >/dev/null

expect_error 'Ratchet run not found' show missing-run
chmod 0644 "$tmp/token"
expect_error 'Ratchet token file unavailable' status
chmod 0600 "$tmp/token"
cp "$tmp/limited" "$tmp/token"
cli ratchet status
expect_error 'Ratchet access denied' runs
kill "$fixture"
wait "$fixture"
fixture=
expect_error "Ratchet unavailable" status
healthy
kill "$daemon"
wait "$daemon"
daemon=
[[ ! -e "$tmp/runtime/yylva/daemon.json" ]]
start_daemon
healthy
expect_error "Ratchet disabled" status
echo "Ratchet bridge passed: scoped reads, event cursor, denied scope, disconnect, standalone"
