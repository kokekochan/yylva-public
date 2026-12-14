#!/usr/bin/env bash
# Synthetic Codex app-server. codex-project.bash installs this file inside its private scratch root.
set -euo pipefail
export GIT_CONFIG_NOSYSTEM=1
tmp=$(cd "$(dirname "$0")" && pwd -P)
[[ "$*" == "app-server --listen stdio://" && "$HOME" == "$tmp/home" ]]
trap 'echo "Unexpected Codex fixture input at line $LINENO" >&2' ERR

receive() {
  IFS= read -r request
  jq -e --arg method "$1" '.method == $method' <<< "$request" >/dev/null
}
reply() {
  jq -c --argjson result "$1" '{id, result:$result}' <<< "$request"
}
event() {
  jq -cn --arg method "$1" --argjson params "$2" --arg thread "$thread" \
    '{method:$method,params:($params + {threadId:$thread})}'
}
turn_started() {
  event turn/started "{\"turn\":{\"id\":\"$1\",\"status\":\"inProgress\",\"items\":[]}}"
}
turn_finished() {
  event item/completed "$(jq -cn --arg id "$1" --arg text "$2" \
    '{turnId:$id,item:{type:"agentMessage",id:("msg-"+$id),phase:"final_answer",text:$text}}')"
  event turn/completed "{\"turn\":{\"id\":\"$1\",\"status\":\"completed\",\"items\":[]}}"
}
record() { echo "$1" >> "$tmp/trace"; }
check_worker() {
  local id attempt=1
  if [[ -f "$tmp/attempt" ]]; then attempt=$(cat "$tmp/attempt"); fi
  id=$(cat "$tmp/authorized")
  [[ "$cwd" == "$tmp/state/yylva/worktrees/$id/edit-$attempt" && $(realpath "$cwd") == "$cwd" ]]
  [[ $(git -C "$cwd" rev-parse --path-format=absolute --git-common-dir) == "$tmp/project/.git" ]]
  [[ $(git -C "$cwd" branch --show-current) == "yylva/$id/edit/$attempt" ]]
  [[ -f "$cwd/proof.txt" && ! -L "$cwd/proof.txt" ]]
}

receive initialize
reply '{}'
receive initialized
receive account/read
jq -e '.params.refreshToken == false' <<< "$request" >/dev/null
reply '{"requiresOpenaiAuth":true,"account":{"type":"chatgpt","planType":"pro"}}'
receive thread/start
jq -e '.params | .model == "fixture" and .modelProvider == "openai" and .approvalPolicy == "never"' <<< "$request" >/dev/null
cwd=$(jq -er .params.cwd <<< "$request")
sandbox=$(jq -er .params.sandbox <<< "$request")
thread="fixture-$$"
case "$sandbox" in
  read-only) policy='{"type":"readOnly"}' ;;
  workspace-write)
    check_worker
    policy='{"type":"workspaceWrite","excludeSlashTmp":true,"excludeTmpdirEnvVar":true,"writableRoots":[],"networkAccess":false}'
    ;;
  *) exit 1 ;;
esac
reply "$(jq -cn --arg cwd "$cwd" --arg id "$thread" --argjson policy "$policy" \
  '{thread:{id:$id},cwd:$cwd,model:"fixture",modelProvider:"openai",approvalPolicy:"never",sandbox:$policy}')"

if [[ "$sandbox" == read-only ]]; then
  receive turn/start
  jq -e --arg thread "$thread" '.params.threadId == $thread' <<< "$request" >/dev/null
  prompt=$(jq -er '.params.input[0].text' <<< "$request")
  case "$prompt" in
    *"orchestrator for a multi-agent run"*)
      [[ "$cwd" == "$tmp/project" && ! -e "$tmp/authorized" ]]
      record plan
      text='{"goal":"Update proof.txt","notes":"","acceptance":["file updated"],"tasks":[{"id":"edit","title":"Update proof","description":"Replace before with after","depends":[],"files":["proof.txt"],"acceptance":["file contains after"],"role":"executor"}]}'
      ;;
    *"independent verifier"*)
      check_worker
      [[ $(cat "$cwd/proof.txt") == after && "$prompt" == *"Updated proof.txt"* ]]
      record verify
      text=$'Verified worker contents\nPASS'
      ;;
    *"Synthesize the completed work"*)
      [[ "$cwd" == "$tmp/project" && $(cat "$cwd/proof.txt") == before ]]
      record synthesize
      text='Fixture walkthrough'
      ;;
    *) exit 1 ;;
  esac
  reply '{"turn":{"id":"read","status":"inProgress","items":[]}}'
  turn_started read
  turn_finished read "$text"
else
  receive thread/goal/set
  jq -e --arg thread "$thread" '.params | .threadId == $thread and .origin == "user"
    and .status == "active" and .tokenBudget == 100000
    and (.objective | contains("executor agent") and contains("proof.txt"))' <<< "$request" >/dev/null
  goal=$(jq -c '.params | {threadId,objective,tokenBudget,status}' <<< "$request")
  record goal
  reply "{\"goal\":$goal}"
  # Only the server starts goal turns. The first turn reports progress, not success.
  turn_started one
  record turn-1
  turn_finished one 'Inspected proof.txt'
  echo "$$" > "$tmp/server.pid"
  echo ready > "$tmp/first-turn"
  for _ in {1..150}; do
    [[ -s "$tmp/continue-goal" ]] && break
    sleep 0.1
  done
  [[ -s "$tmp/continue-goal" ]]
  turn_started two
  check_worker
  [[ $(cat "$cwd/proof.txt") == before ]]
  echo after > "$cwd/proof.txt"
  record turn-2
  if [[ -f "$tmp/stop-after-edit" ]]; then
    echo ready > "$tmp/edited"
    # Remain mid-turn until the isolated daemon dies.
    for _ in {1..150}; do sleep 0.1; done
    exit 1
  fi
  turn_finished two 'Updated proof.txt'
  event thread/goal/updated "$(jq -c '{turnId:"two",goal:(.status="complete")}' <<< "$goal")"
fi
