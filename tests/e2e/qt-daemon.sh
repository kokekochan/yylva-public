#!/usr/bin/env bash
# Test the installed QML layout with a private daemon and synthetic Codex.
# shellcheck source=tests/e2e/codex-project.bash
source "$(dirname "${BASH_SOURCE[0]}")/codex-project.bash"
echo "$id" > authorized
echo resume > continue-goal

# Never put the temporary runtime token on a command line or in a capture.
# Only the generated project's run and the private daemon can enter this test.
jq -ace --arg run "$id" --arg project "$tmp/project" \
  '{port, protocol, token, run: $run, project: $project}' run/yylva/daemon.json |
  awk 'NR == 1 { runtime = $0; next }
    /readonly property var fixtureRuntime: null/ {
      print "  readonly property var fixtureRuntime: (" runtime ")"; next
    }
    { print }' - "$root/tests/qt-daemon/Session.qml" > "$tmp/Session.qml"
bash "$root/tests/e2e/qt-desktop.sh" --fixture "$tmp/Session.qml"
await_status done
diff -u <(printf '%s\n' plan goal turn-1 turn-2 verify synthesize) trace
[[ $(repo rev-parse HEAD) == "$base" && $(repo branch --show-current) == main ]]
[[ $(cat project/proof.txt) == before && -z $(repo status --porcelain --untracked-files=all) ]]
echo "Qt daemon fixture passed with one execution, one apply and a clean undo."
