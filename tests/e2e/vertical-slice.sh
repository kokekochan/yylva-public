#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$ROOT"

TMP="$(mktemp -d)"
DAEMON_PID=""
cleanup() {
  if [[ -n "$DAEMON_PID" ]]; then
    kill "$DAEMON_PID" 2>/dev/null || true
    wait "$DAEMON_PID" 2>/dev/null || true
  fi
  rm -rf "$TMP"
}
trap cleanup EXIT

unset YYLVA_RATCHET_URL YYLVA_RATCHET_TOKEN_FILE YYLVA_BACKEND
export OPENCODE_SERVICE_FILE="$TMP/absent-service" YYLVA_SUPERVISE_OPENCODE=0
export XDG_RUNTIME_DIR="$TMP/runtime"
export XDG_STATE_HOME="$TMP/state"
export XDG_CACHE_HOME="$TMP/cache"
export XDG_CONFIG_HOME="$TMP/config"
mkdir -p "$XDG_RUNTIME_DIR" "$XDG_STATE_HOME" "$XDG_CACHE_HOME" "$XDG_CONFIG_HOME"

bash tests/e2e/install-profile.sh
cargo build --workspace --bins --locked
bash tests/e2e/icons.sh
export XDG_DATA_HOME="$TMP/data"
BIN="$(tools/install-profile development)/bin"
bash tests/e2e/terminal.sh "$BIN"
bash tests/e2e/desktop-images.sh "$BIN"

# A permissive caller must not make new state readable by other users.
(umask 000; exec "$BIN/yylva-d") >"$TMP/daemon.log" 2>&1 &
DAEMON_PID=$!

RUNTIME_FILE="$XDG_RUNTIME_DIR/yylva-dev/yylva/daemon.json"
for _ in $(seq 1 100); do
  if [[ -s "$RUNTIME_FILE" ]]; then
    break
  fi
  if ! kill -0 "$DAEMON_PID" 2>/dev/null; then
    cat "$TMP/daemon.log" >&2
    exit 1
  fi
  sleep 0.1
done

if [[ ! -s "$RUNTIME_FILE" ]]; then
  echo "daemon did not write its runtime file" >&2
  cat "$TMP/daemon.log" >&2
  exit 1
fi

if [[ "$(stat -c '%a' "$RUNTIME_FILE")" != "600" ]]; then
  echo "runtime file permissions are not 0600" >&2
  exit 1
fi
if [[ "$(stat -c '%a' "$XDG_STATE_HOME/yylva-dev/yylva/yylva.db")" != "600" ]]; then
  echo "database permissions are not 0600" >&2
  exit 1
fi
if timeout 5 "$BIN/yylva-d" >"$TMP/second.log" 2>&1 ||
   ! grep -Fq 'another yylva daemon is already running' "$TMP/second.log"; then
  echo "second daemon did not refuse the occupied profile" >&2
  exit 1
fi

PORT="$(jq -r '.port' "$RUNTIME_FILE")"
UNAUTH_CODE="$(curl -s -o "$TMP/unauth.json" -w '%{http_code}' "http://127.0.0.1:$PORT/v1/health")"
if [[ "$UNAUTH_CODE" != "401" ]]; then
  echo "unauthenticated health returned HTTP $UNAUTH_CODE" >&2
  cat "$TMP/unauth.json" >&2
  exit 1
fi

"$BIN/yylva" status --json > "$TMP/status.json"
jq -e '.product == "yylva_" and .protocol == 10 and .status == "ok" and .database == "ok" and .backend == "none"' "$TMP/status.json" >/dev/null

"$BIN/yylva" doctor --json > "$TMP/doctor.json"
jq -e '.daemon.status == "ok" and (.checks | all(.status != "fail"))' "$TMP/doctor.json" >/dev/null

kill -TERM "$DAEMON_PID"
STOPPED=false
for _ in $(seq 1 100); do
  if ! kill -0 "$DAEMON_PID" 2>/dev/null; then
    STOPPED=true
    break
  fi
  sleep 0.1
done
if [[ "$STOPPED" != "true" ]]; then
  echo "daemon did not stop after SIGTERM" >&2
  cat "$TMP/daemon.log" >&2
  kill -KILL "$DAEMON_PID" 2>/dev/null || true
  exit 1
fi
wait "$DAEMON_PID" || true
DAEMON_PID=""

if [[ -e "$RUNTIME_FILE" ]]; then
  echo "daemon left a runtime file behind" >&2
  exit 1
fi

echo "vertical slice ok: CLI -> daemon -> SQLite health"
