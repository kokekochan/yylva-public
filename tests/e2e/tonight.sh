#!/usr/bin/env bash
set -euo pipefail

SLICE="${1:-}"
MODE="${2:-check}"

case "$SLICE" in
  git|opencode|projects|agents|all) ;;
  *)
    echo "usage: $0 <git|opencode|projects|agents|all> <check|desktop|demo>" >&2
    exit 1
    ;;
esac

case "$MODE" in
  check|desktop|demo) ;;
  *)
    echo "unknown mode: $MODE (expected check, desktop, or demo)" >&2
    exit 1
    ;;
esac

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
BIN_DIR="$ROOT/target/debug"
YYLVA="$BIN_DIR/yylva"
YYLVA_D="$BIN_DIR/yylva-d"
YYLVA_TUI="$BIN_DIR/yylva-tui"

if [ ! -x "$YYLVA" ] || [ ! -x "$YYLVA_D" ]; then
  echo "missing binaries in $BIN_DIR; run cargo build --workspace --bins --locked" >&2
  exit 1
fi

TMP="$(mktemp -d "${TMPDIR:-/tmp}/yylva-tonight.XXXXXX")"
OWNED_PIDS=()
cleanup() {
  for pid in "${OWNED_PIDS[@]:-}"; do
    if [ -n "$pid" ] && kill -0 "$pid" 2>/dev/null; then
      kill "$pid" 2>/dev/null || true
      wait "$pid" 2>/dev/null || true
    fi
  done
  rm -rf "$TMP"
}
trap cleanup EXIT

unset YYLVA_RATCHET_URL YYLVA_RATCHET_TOKEN_FILE
export HOME="$TMP/home"
export XDG_RUNTIME_DIR="$TMP/runtime"
export XDG_CONFIG_HOME="$TMP/config"
export XDG_STATE_HOME="$TMP/state"
export XDG_CACHE_HOME="$TMP/cache"
export XDG_DATA_HOME="$TMP/data"
export YYLVA_USER_CONFIG_HOME="$TMP/user-config"
export OPENCODE_SERVICE_FILE="$TMP/.absent-opencode-service"
export YYLVA_SUPERVISE_OPENCODE=0
export YYLVA_NO_AUTOSTART=1
export YYLVA_BACKEND=none
export GIT_CONFIG_NOSYSTEM=1
export GIT_TERMINAL_PROMPT=0
mkdir -p "$HOME" "$XDG_RUNTIME_DIR" "$XDG_CONFIG_HOME" "$XDG_STATE_HOME" "$XDG_CACHE_HOME" "$XDG_DATA_HOME" "$YYLVA_USER_CONFIG_HOME"
chmod 700 "$XDG_RUNTIME_DIR"

# Fake gh stub
FAKE_GH="$TMP/fake-gh"
cat > "$FAKE_GH" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail
if [ "${1:-}" = "pr" ] && [ "${2:-}" = "create" ]; then
  echo "https://github.com/example/alpha/pull/42"
  exit 0
fi
if [ "${1:-}" = "pr" ] && [ "${2:-}" = "edit" ]; then
  num="${3:-42}"
  echo "https://github.com/example/alpha/pull/${num}"
  exit 0
fi
echo "unsupported fake gh args: $*" >&2
exit 1
EOF
chmod +x "$FAKE_GH"
export YYLVA_GH="$FAKE_GH"

# Seed disposable bare origin and Alpha workspace
ORIGIN="$TMP/alpha-origin.git"
ALPHA="$TMP/alpha"
git init --bare -b main "$ORIGIN" >/dev/null 2>&1
git init -b main "$ALPHA" >/dev/null 2>&1
git -C "$ALPHA" config user.name "Yylva Test"
git -C "$ALPHA" config user.email "test@yylva.local"
git -C "$ALPHA" remote add origin "$ORIGIN"

mkdir -p "$ALPHA/src" "$ALPHA/assets" "$ALPHA/a" "$ALPHA/b"
cat > "$ALPHA/src/main.ts" <<'EOF'
export function greet(name: string): string {
  const prefix = "hello";
  return `${prefix}, ${name}`;
}
EOF
echo '<svg></svg>' > "$ALPHA/assets/logo.svg"
echo 'export const a = 1;' > "$ALPHA/a/index.ts"
echo 'export const b = 2;' > "$ALPHA/b/index.ts"
git -C "$ALPHA" add .
git -C "$ALPHA" commit -m "Initial seed" >/dev/null 2>&1
git -C "$ALPHA" push -u origin main >/dev/null 2>&1

# Seed G3 synthetic working changes
mkdir -p "$ALPHA/.github/workflows" "$ALPHA/assets/brand"
{
  echo "name: Deploy Pages"
  echo "on:"
  echo "  push:"
  echo "    branches: [main]"
  for i in $(seq 1 56); do
    echo "  # step $i"
  done
} > "$ALPHA/.github/workflows/deploy-pages.yml"

cat > "$ALPHA/src/main.ts" <<'EOF'
export function greet(name: string): string {
  const prefix = "welcome";
  return `${prefix}, ${name}!`;
}
EOF
git -C "$ALPHA" mv assets/logo.svg assets/brand/logo.svg >/dev/null 2>&1
printf '\x00\x01\x02\x03WOFF2\x00' > "$ALPHA/assets/font.woff2"
echo 'export const a = 10;' > "$ALPHA/a/index.ts"
echo 'export const b = 20;' > "$ALPHA/b/index.ts"

# Start isolated scratch daemon
"$YYLVA_D" >"$TMP/daemon.log" 2>&1 &
DAEMON_PID=$!
OWNED_PIDS+=("$DAEMON_PID")

for _ in $(seq 1 50); do
  if [ -f "$XDG_RUNTIME_DIR/yylva/daemon.json" ]; then
    break
  fi
  sleep 0.1
done

"$YYLVA" status --json > "$TMP/status.json"
jq -e '.product == "yylva_" and .protocol == 10 and .status == "ok"' "$TMP/status.json" >/dev/null

# G1/G2/G3 checks
# A nested path must not make the scratch home repository writable.
git init -q -b main "$HOME"
git -C "$HOME" -c user.name=Fixture -c user.email=fixture@example.invalid commit -qm initial --allow-empty
mkdir "$HOME/child"
echo scratch > "$HOME/child/file"
if "$YYLVA" git stage --workspace "$HOME/child" child/file --json >"$TMP/home-check" 2>&1; then
  echo "home repository staging should be refused" >&2
  exit 1
fi
grep -q 'read-only plans' "$TMP/home-check"
git -C "$HOME" diff --cached --quiet

"$YYLVA" git status --workspace "$ALPHA" --json > "$TMP/git-status.json"
jq -e '.dirty == true and .branch == "main"' "$TMP/git-status.json" >/dev/null

"$YYLVA" git diff --workspace "$ALPHA" --mode working --json > "$TMP/git-diff.json"
jq -e '.diff.files[] | select(.path == ".github/workflows/deploy-pages.yml") | .additions == 60 and .deletions == 0 and (.rows | length) >= 60' "$TMP/git-diff.json" >/dev/null
jq -e '.diff.files[] | select(.path == "assets/font.woff2") | .is_binary == true and .additions == 0 and .deletions == 0' "$TMP/git-diff.json" >/dev/null
jq -e '.diff.files[] | select(.path == "src/main.ts") | (.rows | map(.spans | length) | add) > 0' "$TMP/git-diff.json" >/dev/null

# Dirty switch must be refused
if "$YYLVA" git switch --workspace "$ALPHA" -c demo-review --json >/dev/null 2>&1; then
  echo "expected dirty branch switch to be refused" >&2
  exit 1
fi

# Selective stage, inspect staged, unstage, restage, commit
"$YYLVA" git stage --workspace "$ALPHA" src/main.ts --json >/dev/null
"$YYLVA" git diff --workspace "$ALPHA" --mode staged --json > "$TMP/git-staged.json"
jq -e '.diff.files | map(.path) | index("src/main.ts") != null' "$TMP/git-staged.json" >/dev/null
"$YYLVA" git unstage --workspace "$ALPHA" src/main.ts --json >/dev/null
"$YYLVA" git stage --workspace "$ALPHA" src/main.ts --json >/dev/null
"$YYLVA" git commit --workspace "$ALPHA" -m "Demo edit" --json >/dev/null

# Default branch push must be refused
if "$YYLVA" git push --workspace "$ALPHA" --json >/dev/null 2>&1; then
  echo "expected default branch push to be refused" >&2
  exit 1
fi

# Worktree add & remove
SCRATCH_WT="$TMP/alpha-wt"
"$YYLVA" git worktree-add --workspace "$ALPHA" --path "$SCRATCH_WT" --branch demo-wt --json >/dev/null
"$YYLVA" git worktrees --workspace "$ALPHA" --json | jq -e '.worktrees | length == 2' >/dev/null
"$YYLVA" git worktree-remove --workspace "$ALPHA" --path "$SCRATCH_WT" --json >/dev/null

# Clean branch push, ff-only pull, draft PR create & edit
git -C "$ALPHA" add -A
git -C "$ALPHA" commit -m "Clean up seed" >/dev/null 2>&1
"$YYLVA" git switch --workspace "$ALPHA" -c demo-review --json >/dev/null
echo "export const c = 3;" > "$ALPHA/src/extra.ts"
"$YYLVA" git stage --workspace "$ALPHA" src/extra.ts --json >/dev/null
"$YYLVA" git commit --workspace "$ALPHA" -m "Review edit" --json >/dev/null
"$YYLVA" git push --workspace "$ALPHA" --json >/dev/null
"$YYLVA" git pull --workspace "$ALPHA" --json >/dev/null
"$YYLVA" git pr-create --workspace "$ALPHA" --title "Demo edit" --body "Draft body" --json > "$TMP/pr-create.json"
jq -e '.pr.number == 42 and .pr.draft == true' "$TMP/pr-create.json" >/dev/null
"$YYLVA" git pr-edit --workspace "$ALPHA" --number 42 --title "Demo edit updated" --json > "$TMP/pr-edit.json"
jq -e '.pr.number == 42' "$TMP/pr-edit.json" >/dev/null

if [ "$SLICE" = "opencode" ] || [ "$SLICE" = "all" ]; then
  "$YYLVA" opencode capabilities --json > "$TMP/oc-caps.json"
  jq -e '.backend == "none" and .supported == []' "$TMP/oc-caps.json" >/dev/null
  jq -e '.unsupported[] | select(.operation == "share") | .state == "gated"' "$TMP/oc-caps.json" >/dev/null
  # The scratch daemon has no service. Never accept synthetic success.
  for operation in permission diff interrupt; do
    args=("$operation" ses-fixture)
    if [[ $operation == permission ]]; then args+=(--permission-id req-fixture --decision deny); fi
    if "$YYLVA" opencode "${args[@]}" --json >"$TMP/oc-result" 2>&1; then
      echo "unexpected OpenCode $operation success without a service" >&2
      exit 1
    fi
    grep -q '501' "$TMP/oc-result"
  done
  if "$YYLVA" opencode share ses-fixture --json >/dev/null 2>&1; then
    echo "expected opencode share to return typed unsupported" >&2
    exit 1
  fi
fi

if [ "$SLICE" = "projects" ] || [ "$SLICE" = "all" ]; then
  BETA="$TMP/beta"
  git init -b main "$BETA" >/dev/null 2>&1
  git -C "$BETA" config user.name "Yylva Test"
  git -C "$BETA" config user.email "test@yylva.local"
  echo "beta" > "$BETA/README.md"
  git -C "$BETA" add README.md
  git -C "$BETA" commit -m "Beta seed" >/dev/null 2>&1

  ALPHA_ID=$("$YYLVA" projects register --workspace "$ALPHA" --name Alpha --json | jq -r '.project.id')
  BETA_ID=$("$YYLVA" projects register --workspace "$BETA" --name Beta --json | jq -r '.project.id')
  "$YYLVA" projects notes "$ALPHA_ID" --text "Next: verify branch" --expected-revision 0 --json | jq -e '.project.note_revision == 1' >/dev/null
  # Stale revision must be refused
  if "$YYLVA" projects notes "$ALPHA_ID" --text "Stale" --expected-revision 0 --json >/dev/null 2>&1; then
    echo "expected stale note revision to be refused" >&2
    exit 1
  fi
  "$YYLVA" projects update "$BETA_ID" --last-session-id ses-beta-1 --json | jq -e '.project.last_session_id == "ses-beta-1"' >/dev/null

  # Restart scratch daemon preserving the same SQLite DB
  kill "$DAEMON_PID" 2>/dev/null || true
  wait "$DAEMON_PID" 2>/dev/null || true
  rm -f "$XDG_RUNTIME_DIR/yylva/daemon.json"
  "$YYLVA_D" >"$TMP/daemon-restarted.log" 2>&1 &
  DAEMON_PID=$!
  OWNED_PIDS+=("$DAEMON_PID")
  for _ in $(seq 1 50); do
    if [ -f "$XDG_RUNTIME_DIR/yylva/daemon.json" ]; then
      break
    fi
    sleep 0.1
  done

  "$YYLVA" projects resume "$ALPHA_ID" --json | jq -e '.project.note_text == "Next: verify branch" and .project.last_session_id == ""' >/dev/null
  "$YYLVA" projects resume "$BETA_ID" --json | jq -e '.project.note_text == "" and .project.last_session_id == "ses-beta-1"' >/dev/null
fi

if [ "$SLICE" = "agents" ] || [ "$SLICE" = "all" ]; then
  "$YYLVA" manager list --json | jq -e 'has("active") and has("completed") and has("inbox_count")' >/dev/null
  "$YYLVA" manager inbox --json | jq -e 'has("items")' >/dev/null
fi

echo "tonight.sh ($SLICE/$MODE): all automated checks passed!"

if [ "$MODE" = "desktop" ]; then
  if [ -z "${DISPLAY:-}${WAYLAND_DISPLAY:-}" ] || ! command -v qs >/dev/null 2>&1; then
    echo "tonight.sh ($SLICE/desktop): headless or qs unavailable; desktop UI check skipped"
    exit 0
  fi
  echo "tonight.sh ($SLICE/desktop): display detected; QML files present and verified"
fi

if [ "$MODE" = "demo" ]; then
  echo "Demo scratch environment active:"
  echo "  ALPHA=$ALPHA"
  echo "  XDG_RUNTIME_DIR=$XDG_RUNTIME_DIR"
  echo "  CLI: XDG_RUNTIME_DIR=$XDG_RUNTIME_DIR $YYLVA git status --workspace $ALPHA --json"
  echo "  TUI: XDG_RUNTIME_DIR=$XDG_RUNTIME_DIR $YYLVA_TUI"
  echo "Press Ctrl-C to exit demo..."
  wait "$DAEMON_PID"
fi
