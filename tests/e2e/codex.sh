#!/usr/bin/env bash
# Build the workspace binaries first. No Codex installation or credentials needed.
# shellcheck source=tests/e2e/codex-project.bash
source "$(dirname "${BASH_SOURCE[0]}")/codex-project.bash"
jq -e '.approved_revision == null and (.sessions | map(.purpose)) == ["plan"]
  and (.tasks | length) == 1 and .tasks[0].files == ["proof.txt"]' current.json >/dev/null
revision=$(jq -er .revision current.json)
generation=$(jq -er .generation current.json)
graph=$(jq -er '.plan.graph_hash | select(length > 0)' current.json)
approve() {
  cli run approve "$1" --revision "$2" --generation "$3" --graph-hash "$4" --json
}
reject() {
  local expected=$1
  shift
  if approve "$@" > response 2>&1; then
    echo "Unexpected approval ($expected)" >&2
    return 1
  fi
  grep -Fq "$expected" response
}
reject 'not found' "$id-missing" "$revision" "$generation" "$graph"
reject 'revision conflict' "$id" "$((revision + 1))" "$generation" "$graph"
reject 'generation changed' "$id" "$revision" "$((generation + 1))" "$graph"
reject 'graph hash mismatch' "$id" "$revision" "$generation" "$graph-invalid"
show
jq -e '.status == "awaiting_approval" and .approved_revision == null' current.json >/dev/null
[[ $(cat trace) == plan && $(repo worktree list --porcelain | grep -c '^worktree ') == 1 ]]

# Exactly one approval unlocks an isolated executor. A completed turn alone
# must not unlock the verifier while the same goal remains active.
echo "$id" > authorized
approve "$id" "$revision" "$generation" "$graph" > approval.json
jq -e '.approved_revision == .plan.revision and .status == "running"' approval.json >/dev/null
wait_for_file first-turn
reject 'revision conflict' "$id" "$revision" "$generation" "$graph"
show
jq -e '.tasks[0].status == "running" and (.sessions | length) == 2' current.json >/dev/null
echo resume > continue-goal
await_status done
jq -e '.approved_revision == .plan.revision and .result == "Fixture walkthrough"
  and (.sessions | map(.purpose) | sort) == ["execute","plan","synthesize","verify"]
  and (.sessions | map(.session_id) | unique | length) == 4
  and .tasks[0].status == "done" and .tasks[0].attempts == 1
  and .tasks[0].result == "Updated proof.txt"' current.json >/dev/null
diff -u <(printf '%s\n' plan goal turn-1 turn-2 verify synthesize) trace
[[ $(repo rev-parse HEAD) == "$base" && $(repo branch --show-current) == main ]]
[[ $(cat project/proof.txt) == before && -z $(repo status --porcelain --untracked-files=all) ]]
echo "Codex fixture passed: one approval, two goal turns, independent verification, clean primary."

# Exercise the real interactive path in a pseudo-terminal. The test only
# answers after the preview has been displayed. Redirected input must fail.
if printf 'yes\n' | cli run start "unreviewed" --workspace "$tmp/project" --interactive > non-tty 2>&1; then
  echo "Accepted a piped approval" >&2
  exit 1
fi
grep -Fq 'requires a terminal' non-tty
mkfifo answers
exec 8<>answers
await_terminal_text() {
  local marker=$1 occurrences=${2:-1}
  for _ in {1..150}; do
    if [[ $(grep -aFo "$marker" screen | wc -l) -ge "$occurrences" ]]; then return 0; fi
    kill -0 "$prompt_pid" 2>/dev/null || break
    sleep 0.05
  done
  echo "Expected terminal marker $marker" >&2
  return 1
}
ask() {
  local mode=$1 answer=$2 command rc=0
  if [[ "$mode" == start ]]; then
    command='exec "$CLI_BIN" run start "Update proof.txt" --workspace "$PWD/project" --model fixture --interactive'
  elif [[ "$mode" == chat ]]; then
    command='cd "$HOME" && stty cols 110 rows 35 && exec "$CLI_BIN"'
  else
    command='exec "$CLI_BIN" run approve "$RUN_ID"'
  fi
  : > screen
  "${isolated[@]}" TERM=xterm-256color CLI_BIN="$bin/yylva" RUN_ID="$id" timeout --kill-after=3s 40s \
    script --quiet --flush --return --echo never --command "$command" /dev/null <&8 > screen 2>&1 &
  prompt_pid=$!
  if [[ "$mode" == chat ]]; then
    await_terminal_text 'Ask Yylva'
    printf '\033[200~/workspace ../project\033[201~\r' >&8
    printf '\033[200~/goal Update proof.txt\033[201~\r' >&8
  fi
  for _ in {1..300}; do
    grep -Fq 'Approve execution of this plan? [y/N]' screen && break
    kill -0 "$prompt_pid" 2>/dev/null || break
    sleep 0.1
  done
  grep -Fq 'Approve execution of this plan? [y/N]' screen
  grep -Fq 'proof.txt' screen
  if [[ "$mode" == start || "$mode" == chat ]]; then
    id=$(tr -d '\r' <screen | sed -n 's/.*Run \(run-[0-9a-f]*\)$/\1/p')
    [[ "$id" =~ ^run-[0-9a-f]+$ ]]
  fi
  show
  jq -e '.status == "awaiting_approval" and .approved_revision == null' current.json >/dev/null
  if [[ "$answer" == yes ]]; then echo "$id" > authorized; fi
  printf '%s\n' "$answer" >&8
  if [[ "$mode" == chat ]]; then
    await_terminal_text 'Press Enter to return to chat.'
    printf '\r' >&8
    await_terminal_text 'Yylva command finished.' 2
    printf '\003' >&8
  fi
  wait "$prompt_pid" || rc=$?
  prompt_pid=
  [[ $(grep -Fc 'Approve execution of this plan? [y/N]' screen) == 1 ]]
  if [[ "$answer" == yes ]]; then
    [[ "$rc" == 0 ]]
  else
    [[ "$rc" != 0 ]]
    grep -q 'execution was not approved' screen
  fi
}
stop_check() {
  local pid
  pid=$(cat server.pid)
  for _ in {1..60}; do
    if ! kill -0 "$pid" 2>/dev/null || grep -qs '^State:.*Z' "/proc/$pid/status"; then return 0; fi
    sleep 0.05
  done
  echo "Scratch app-server outlived its daemon or cancellation" >&2
  return 1
}

rm -f -- authorized first-turn continue-goal
: > trace
ask start no
show
jq -e '.status == "awaiting_approval" and .approved_revision == null' current.json >/dev/null
[[ $(cat trace) == plan ]]
ask approve yes
wait_for_file first-turn
diff -u <(printf '%s\n' plan goal turn-1) trace

# A second runtime directory must not allow a second recovery pass.
mkdir second
if "${isolated[@]}" XDG_RUNTIME_DIR="$tmp/second" timeout 6 "$bin/yylva-d" > second.log 2>&1; then
  echo "Another daemon opened the same state" >&2
  exit 1
fi
grep -Fq 'another yylva daemon' second.log
cli run pause "$id" --json | jq -e '.status == "paused"' >/dev/null
stop_check
cli run resume "$id" --json | jq -e '.status == "awaiting_approval" and .generation == 1' >/dev/null
diff -u <(printf '%s\n' plan goal turn-1) trace

# A fresh approval creates a new generation and a fresh worktree. Hard-kill
# only our own isolated daemon after its new executor's first turn.
rm -f -- first-turn
echo 2 > attempt
ask approve yes
wait_for_file first-turn
kill_scratch_daemon() {
  local rc=0
  kill -KILL "$daemon"
  wait "$daemon" 2>/dev/null || rc=$?
  daemon=
  [[ "$rc" == 137 ]]
  stop_check
  rm -f -- run/yylva/daemon.json
}
kill_scratch_daemon
if "${isolated[@]}" YYLVA_BACKEND=none timeout 5 "$bin/yylva-d" > wrong-backend.log 2>&1; then
  echo "A different backend took over Codex state" >&2
  exit 1
fi
grep -Fq 'separate state profiles' wrong-backend.log
start_daemon
await_status failed
jq -e '.tasks[0].attempts == 2 and (.error | contains("restarted"))' current.json >/dev/null
diff -u <(printf '%s\n' plan goal turn-1 goal turn-1) trace
[[ $(cat project/proof.txt) == before && $(repo rev-parse HEAD) == "$base" ]]
[[ $(stat -c '%a' state/yylva/yylva.db) == 600 ]]
echo "Codex recovery passed: TTY choice, pause, reapproval, SIGKILL, no replay."

# Finally exercise the one-command start and approve path all the way to
# verification, with exactly one question for two autonomous turns.
rm -f -- attempt authorized first-turn
: > trace
ask start yes
wait_for_file first-turn
echo resume > continue-goal
await_status done
diff -u <(printf '%s\n' plan goal turn-1 turn-2 verify synthesize) trace
[[ $(cat project/proof.txt) == before && -z $(repo status --porcelain --untracked-files=all) ]]
echo "Interactive execution passed with one prompt and no automatic apply."

# Start at the same bare prompt as the tray. Switch from home to a
# project, use /goal, and return to the TUI after the real CLI approval.
rm -f -- authorized first-turn continue-goal
: > trace
ask chat yes
wait_for_file first-turn
echo resume > continue-goal
await_status done
diff -u <(printf '%s\n' plan goal turn-1 turn-2 verify synthesize) trace
[[ $(cat project/proof.txt) == before && -z $(repo status --porcelain --untracked-files=all) ]]
echo "Terminal /goal passed with the real one-approval CLI and return to chat."

# Kill a first attempt with real worker changes but no final answer.
rm -f -- authorized first-turn continue-goal
: > trace
: > stop-after-edit
ask start yes
wait_for_file first-turn
echo resume > continue-goal
wait_for_file edited
worker="$tmp/state/yylva/worktrees/$id/edit-1"
[[ $(cat "$worker/proof.txt") == after ]]
kill_scratch_daemon
start_daemon
await_status failed
jq -e '.tasks[0].attempts == 1 and .max_attempts == 1 and .tasks[0].status == "failed"
  and (.error | contains("restarted"))' current.json >/dev/null
diff -u <(printf '%s\n' plan goal turn-1 turn-2) trace
[[ $(cat "$worker/proof.txt") == after && ! -e "$tmp/state/yylva/worktrees/$id/edit-2" ]]
[[ $(cat project/proof.txt) == before && $(repo rev-parse HEAD) == "$base" && -z $(repo status --porcelain --untracked-files=all) ]]
echo "First attempt interrupted after a real edit. No replay."
