#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
# Keep the three decoys entirely out of the user's checkout, including when
# this test runs directly or in parallel. Reuse Git's tracked-file selection.
mkdir -p "$tmp/checkout/tools"
git ls-files -z -- apps/desktop apps/agents apps/shared packaging/linux \
  ':!apps/desktop/secret.json' ':!apps/desktop/.env' ':!apps/agents/transcript.db' |
  git checkout-index --stdin -z --prefix="$tmp/checkout/"
cp -- tools/install-profile tools/stage-qml "$tmp/checkout/tools/"
GIT_DIR=$(git rev-parse --absolute-git-dir)
export GIT_DIR GIT_WORK_TREE="$tmp/checkout"
cd "$GIT_WORK_TREE"
export XDG_DATA_HOME="$tmp/data space" XDG_RUNTIME_DIR="$tmp/run" XDG_STATE_HOME="$tmp/state"
export CARGO_TARGET_DIR="$tmp/target"
tools/install-profile development --dry-run
if tools/install-profile development 2>/dev/null; then exit 1; fi
[[ ! -e $XDG_DATA_HOME ]]
for mode in debug release; do
  mkdir -p "$CARGO_TARGET_DIR/$mode"
  for name in yylva yylva-d yylva-tui; do
    file="$CARGO_TARGET_DIR/$mode/$name"
    cat > "$file" <<'STUB'
#!/usr/bin/env bash
case "$1" in
  runtime-path) echo "$YYLVA_RUNTIME_FILE"; exit 0 ;;
  service-mode) echo "$YYLVA_OPENCODE_READ_ONLY/$YYLVA_SUPERVISE_OPENCODE"; exit 0 ;;
  profile-paths)
    echo "$XDG_RUNTIME_DIR|$XDG_STATE_HOME|$XDG_CONFIG_HOME|$XDG_CACHE_HOME"
    exit 0 ;;
  nested-terminal)
    if [[ $2 == gui ]]; then export XDG_RUNTIME_DIR=${XDG_RUNTIME_DIR%/yylva-dev}; fi
    exec "$3" profile-paths ;;
esac
STUB
    echo "echo $mode" '"$XDG_RUNTIME_DIR" "$XDG_STATE_HOME" "$1"' >> "$file"
    chmod +x "$file"
  done
done
printf '{"token":"decoy"}' > apps/desktop/secret.json
printf 'TOKEN=decoy\n' > apps/desktop/.env
printf 'decoy\n' > apps/agents/transcript.db
dev=$(tools/install-profile development)
prod=$(tools/install-profile production)
[[ ! -e $dev/share/yylva/qml/yylva/secret.json ]]
[[ ! -e $dev/share/yylva/qml/yylva/.env ]]
[[ ! -e $dev/share/yylva/qml/yylva.agents/transcript.db ]]
for name in oc yylva-app; do
  [[ ! -e "$dev/share/yylva/qml/yylva/bin/$name" ]]
  [[ -x "$prod/share/yylva/qml/yylva/bin/$name" ]]
  cmp "apps/desktop/bin/$name" "$prod/share/yylva/qml/yylva/bin/$name"
done
[[ $(tools/install-profile development) != "$dev" ]]
for name in yylva yylva-d yylva-tui; do
  [[ $("$dev/bin/$name" "test arg") == "debug $tmp/run/yylva-dev $tmp/state/yylva-dev test arg" ]]
  [[ $("$prod/bin/$name" "test arg") == "release $tmp/run $tmp/state test arg" ]]
done
[[ $(YYLVA_OPENCODE_READ_ONLY=0 YYLVA_SUPERVISE_OPENCODE=1 "$dev/bin/yylva-d" service-mode) == 1/0 ]]
[[ $(YYLVA_OPENCODE_READ_ONLY=0 YYLVA_SUPERVISE_OPENCODE=1 "$prod/bin/yylva-d" service-mode) == 0/1 ]]

# Test the launcher's discovery contract without calling a shell or service.
mkdir "$tmp/commands" "$tmp/home"
for command in bash dirname readlink head; do
  ln -s "$(command -v "$command")" "$tmp/commands/$command"
done
printf '%s\n' '#!/bin/sh' 'exit 0' > "$tmp/commands/systemctl"
printf '%s\n' '#!/bin/sh' 'test "$1" = -n || exit 1' 'echo "$YYLVA_RUNTIME_FILE"' > "$tmp/commands/qs"
chmod 700 "$tmp/commands"/{systemctl,qs}
runtime_file() {
  local command=$1
  shift
  env -i HOME="$tmp/home" PATH="$tmp/commands" "$@" "$command" runtime-path
}
for entry in "$prod/bin/yylva" "$prod/share/yylva/qml/yylva/bin/yylva-app"; do
  [[ $(runtime_file "$entry" XDG_RUNTIME_DIR="$tmp/run" XDG_STATE_HOME="$tmp/state") == "$tmp/run/yylva/daemon.json" ]]
  [[ $(runtime_file "$entry" XDG_STATE_HOME="$tmp/custom state") == "$tmp/custom state/yylva/run/daemon.json" ]]
  [[ $(runtime_file "$entry") == "$tmp/home/.local/state/yylva/run/daemon.json" ]]
done
[[ $(runtime_file "$dev/bin/yylva" XDG_RUNTIME_DIR="$tmp/run") == "$tmp/run/yylva-dev/yylva/daemon.json" ]]
if runtime_file "$dev/bin/yylva" 2>/dev/null; then exit 1; fi

# Only a nested development wrapper may reuse an already isolated directory.
fresh=(env -i HOME="$tmp/home" PATH="$tmp/commands" XDG_RUNTIME_DIR="$tmp/run"
  XDG_STATE_HOME="$tmp/state" XDG_CONFIG_HOME="$tmp/config" XDG_CACHE_HOME="$tmp/cache")
expected="$tmp/run/yylva-dev|$tmp/state/yylva-dev|$tmp/config/yylva-dev|$tmp/cache/yylva-dev"
[[ $("${fresh[@]}" "$dev/bin/yylva" profile-paths) == "$expected" ]]
for parent in cli gui; do
  [[ $("${fresh[@]}" "$dev/bin/yylva" nested-terminal "$parent" "$dev/bin/yylva") == "$expected" ]]
done
[[ $("${fresh[@]}" XDG_CACHE_HOME="$tmp/cache/yylva-dev" "$dev/bin/yylva" profile-paths) == "$expected/yylva-dev" ]]

for dir in "$dev" "$prod"; do
  (cd "$dir" && sha256sum -c SHA256SUMS)
  [[ -f "$dir/share/yylva/qml/yylva/Panel.qml" ]]
  [[ -f "$dir/share/yylva/qml/yylva/NumberedDiff.qml" ]]
  [[ -f "$dir/share/yylva/qml/yylva.agents/Main.qml" ]]
  [[ -f "$dir/share/yylva/qml/yylva/agents/Main.qml" ]]
  [[ ! -e "$dir/share/yylva/qml/yylva/bin/lucia-agentchat-app" ]]
  for module in yylva yylva.agents yylva/agents; do
    root="$dir/share/yylva/qml/$module"
    [[ ! -L "$root/shared" && ! -e "$root/YylvaClient.qml" ]]
    cmp apps/shared/qmldir "$root/shared/qmldir"
    cmp apps/shared/YylvaClient.qml "$root/shared/YylvaClient.qml"
  done
  diff -r "$dir/share/yylva/qml/yylva.agents" "$dir/share/yylva/qml/yylva/agents"
  if find "$dir/share" -type f \( -name '*.py' -o -name '*.pyc' -o -name '.env' \) | grep -q .; then
    echo "forbidden file staged" >&2
    exit 1
  fi
done
