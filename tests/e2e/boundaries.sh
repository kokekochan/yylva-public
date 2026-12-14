#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")/../.."

fail() {
  echo "boundary violation: $*" >&2
  exit 1
}

# Keep the checkout portable. A user-supplied workspace may still be resolved
# relative to home, but integrations cannot assume a particular home layout.
long=$(git ls-files -z -- '*.qml' | xargs -0 awk 'FNR == 601 { print FILENAME }')
[[ -z $long ]] || fail "QML file over 600 lines: $long"
[[ $(git ls-files -- 'apps/*/YylvaClient.qml') == apps/shared/YylvaClient.qml ]] ||
  fail "keep exactly one shared daemon client"
grep -Fxq 'YylvaClient 1.0 YylvaClient.qml' apps/shared/qmldir ||
  fail "missing shared daemon client export"
for app in apps/desktop apps/agents; do
  [[ $app/shared/YylvaClient.qml -ef apps/shared/YylvaClient.qml ]] ||
    fail "$app cannot resolve the shared daemon client"
  if ! git grep -q '^import "shared" as Shared$' -- "$app/*.qml" ||
     ! git grep -qF 'Shared.YylvaClient {' -- "$app/*.qml"; then
    fail "$app must import and use the shared daemon client"
  fi
done
sources=('apps/*.qml' 'apps/*.js' 'apps/*.mjs')
if git grep -niE 'lucia|dazibao|\bpython([0-9.]+)?\b|[.]py[co]?\b' -- "${sources[@]}"; then
  fail "personal plugin or Python hint in the presentation layer"
fi
if git grep -nE '~/|\$[{]?HOME[}]?/|/(home|Users)/' -- "${sources[@]}" ||
   git grep -niE "(env\\(['\"]HOME['\"]\\)|\\bhome(Dir|Path)?)\\s*\\+\\s*['\"]/[^'\"]" -- "${sources[@]}"; then
  fail "hard-coded home directory in the presentation layer"
fi
echo "Shared QML module, file sizes and portable paths verified"

# The daemon owns run state and scheduling. QML may render daemon view models
# and submit commands, but must not persist a competing run or invoke a local
# scheduler/state machine.
if git grep -q 'active-run\.json' -- "${sources[@]}"; then
  fail "QML persists an active-run.json state machine"
fi
if grep -n -E 'function (createRun|parsePlan|readyTasks|runningTasks|scheduleTasks|startSynthesis|dispatchTask|dispatchVerifier|handleRunSessionIdle)\s*\(' apps/desktop/Orchestrator.js >/dev/null 2>&1; then
  fail "Orchestrator.js contains business logic"
fi
if git grep -nE 'Orchestrator\.(createRun|parsePlan|scheduleTasks|readyTasks|runningTasks)' -- "${sources[@]}"; then
  fail "QML invokes the removed orchestration state machine"
fi
if git grep -n 'function scheduleTasks\s*(' -- "${sources[@]}"; then
  fail "QML still defines a task scheduler"
fi

# Credentials and provider transport belong to the daemon. The only QML
# XMLHttpRequest is the authenticated daemon client.
if git grep -nE '/v1/proxy|\b(ProxyRequest|pathFromUrl)\b|\b(fn|function) +proxy[ (]|\.proxy\(' \
  -- 'crates/*.rs' "${sources[@]}"; then
  fail "a generic provider transport has returned"
fi
if git grep -nE '/api/|[Aa]uthorization: *Basic|\.basic_auth\(|\bservicePassword\b' \
  -- "${sources[@]}"; then
  fail "a presentation component handles upstream paths or credentials"
fi
if git grep -nE '\.request_json\(|Method::from_bytes\(|pub +async +fn +request_json\(' \
  -- 'crates/yylva-daemon/src/*.rs' 'crates/yylva-core/src/*.rs' ||
  git grep -nE 'pub(\([^)]*\))? +async +fn +request_json\(' -- 'crates/yylva-opencode/src/*.rs'; then
  fail "provider methods and paths must be private to the typed adapter"
fi
# QtQuick.Controls.Basic is a controls style. A Basic authentication prefix
# starts at the beginning of a value, never inside that dotted module name.
if git grep -nE '(^|[^.])Basic[[:space:]]|DAEMON_PASSWORD|cachedAuthPassword|XMLHttpRequest' \
  -- "${sources[@]}" ':!apps/shared/YylvaClient.qml'; then
  fail "a presentation component bypasses the daemon transport or handles credentials"
fi
if git grep -nE 'replyPermission\("always"\)|applyPermissionRulesToKnownSessions|permissionMode|effect: "allow"' \
  -- "${sources[@]}"; then
  fail "a desktop permission reply must be limited to one selected request"
fi
if git grep -nE 'opencode",[[:space:]]*"service' -- "${sources[@]}"; then
  fail "QML directly controls the OpenCode service"
fi
if git grep -n '\.\./yylva[^" ]*\.agents' -- 'apps/desktop/*.qml'; then
  fail "Agents panel escapes the desktop QML sandbox"
fi
if [[ ! -e apps/desktop/agents/Main.qml ]]; then
  fail "embedded Agents source is missing"
fi
for entry in apps/desktop/{BarWidget,Panel}.qml; do
  grep -Fq '.openYylvaTerminal()' "$entry" || fail "missing Yylva terminal action in $entry"
  if grep -Fq 'omarchy-agent --pick' "$entry"; then fail "unexpected external picker in $entry"; fi
  grep -Fq 'YylvaBarButton {' "$entry" || fail "missing shared green button in $entry"
done
if ! grep -Fq 'color: button.markColor' apps/desktop/YylvaBarButton.qml ||
   ! grep -Fq 'YylvaPopup {' apps/desktop/Panel.qml ||
   ! grep -Fq 'YylvaRim {' apps/desktop/App.qml ||
   ! grep -Fq 'borderSpec: Border.flat(rimColor,' apps/desktop/YylvaPopup.qml ||
   ! grep -Fq 'readonly property color yylvaGreen: "#5eea8c"' apps/agents/Panel.qml ||
   ! grep -Fq 'activeColor: root.accent' apps/agents/Panel.qml ||
   ! grep -Fq 'borderSpec: Border.flat(root.accent,' apps/agents/Panel.qml; then
  fail "tray buttons and panel borders must use the active theme with a green default"
fi
if grep -Eq 'Commons.Color.(accent|urgent)|bar.urgent' apps/agents/Panel.qml ||
   grep -Eq 'color: appRoot.urgentColor' apps/desktop/AgentView.qml; then
  fail "a shell or alert color overrides the Yylva identity"
fi

if [[ $(git grep -hF 'spec.agent = root.currentAgent' -- 'apps/desktop/*.qml' | wc -l) != 3 ]] ||
   ! git grep -Fq 'readonly property string currentAgent: chatScope.agent' -- 'apps/desktop/*.qml' ||
   git grep -nE 'currentAgent[[:space:]]*=[^=]' -- 'apps/desktop/*.qml'; then
  fail "new chat, command and background starts must use the scoped agent"
fi

# Agents must prefer the daemon usage service over the legacy external
# collector process when capability negotiation succeeds.
if ! grep -q 'daemonUsageAvailable' apps/agents/Main.qml; then
  fail "Agents has no daemon-owned usage path"
fi
if ! grep -q 'running: !root.daemonUsageAvailable' apps/agents/Main.qml; then
  fail "Agents can run a competing collector scheduler"
fi

echo "QML/daemon boundary checks passed"
