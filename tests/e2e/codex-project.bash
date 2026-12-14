# Shared, offline two-turn team run. Returns in a private temporary directory
# before approval, with a cleanup trap that stops only the fixture daemon.
set -euo pipefail
umask 077
root=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd -P)
bin=$(cd "${1:-${CARGO_TARGET_DIR:-"$root/target"}/debug}" && pwd -P)
[[ -x "$bin/yylva" && -x "$bin/yylva-d" ]] || { echo "Missing yylva binaries" >&2; exit 1; }

tmp=$(mktemp -d)
tmp=$(cd "$tmp" && pwd -P)
daemon=
prompt_pid=
cleanup() {
  if [[ -n "$prompt_pid" ]]; then
    kill "$prompt_pid" 2>/dev/null || true
    wait "$prompt_pid" 2>/dev/null || true
  fi
  if [[ -n "$daemon" ]]; then
    kill "$daemon" 2>/dev/null || true
    wait "$daemon" 2>/dev/null || true
  fi
  rm -rf -- "$tmp"
}
trap cleanup EXIT
trap 'echo "Codex fixture failed at line $LINENO" >&2' ERR
mkdir "$tmp"/{home,run,state,cache,config,data,codex-home}
install -m 700 "$root/tests/e2e/codex-fixture.sh" "$tmp/codex"
cd "$tmp"
isolated=(env -i PATH=/usr/bin:/bin HOME="$tmp/home" TMPDIR="$tmp"
  XDG_RUNTIME_DIR="$tmp/run" XDG_STATE_HOME="$tmp/state" XDG_CACHE_HOME="$tmp/cache"
  XDG_CONFIG_HOME="$tmp/config" XDG_DATA_HOME="$tmp/data"
  GIT_CONFIG_NOSYSTEM=1 GIT_TERMINAL_PROMPT=0
  OPENCODE_SERVICE_FILE="$tmp/absent" YYLVA_SUPERVISE_OPENCODE=0
  YYLVA_BACKEND=codex YYLVA_CODEX_BIN="$tmp/codex" CODEX_HOME="$tmp/codex-home"
  YYLVA_CODEX_MODEL=fixture YYLVA_CODEX_GOAL_TOKENS=100000)
cli() { "${isolated[@]}" "$bin/yylva" "$@"; }
repo() { "${isolated[@]}" git -C "$tmp/project" "$@"; }
wait_for_file() {
  for _ in {1..150}; do
    [[ -s "$1" ]] && return 0
    kill -0 "$daemon" || break
    sleep 0.1
  done
  echo "Timed out waiting for $1" >&2
  return 1
}

mkdir project
repo init -q -b main
echo before > project/proof.txt
repo add proof.txt
repo -c user.name=Fixture -c user.email=fixture@example.invalid commit -qm seed
base=$(repo rev-parse HEAD)
start_daemon() {
  "${isolated[@]}" "$bin/yylva-d" > daemon.log 2>&1 &
  daemon=$!
  wait_for_file run/yylva/daemon.json
  cli status --json | jq -e '.status == "ok" and .backend == "codex"' >/dev/null
}
start_daemon

id=$(cli run start "Update proof.txt" --workspace "$tmp/project" --mode team --model fixture --json |
  jq -er '.id | select(length > 0)')
show() { cli run show "$id" --json > current.json; }
await_status() {
  local expected=$1 status
  for _ in {1..150}; do
    show
    status=$(jq -er '.status' current.json)
    [[ "$status" == "$expected" ]] && return 0
    case "$status" in failed|cancelled|done) break ;; esac
    sleep 0.2
  done
  echo "Expected $expected, got $status" >&2
  return 1
}
await_status awaiting_approval
