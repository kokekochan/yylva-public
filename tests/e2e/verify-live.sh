#!/usr/bin/env bash
# Exercise the exact entry points. Even the positive confirmation here uses
# only an invalid synthetic file and must stop before starting a process.
set -euo pipefail
cd "$(dirname "$0")/../.."
umask 077
scratch=$(mktemp -d)
trap 'rm -rf -- "$scratch"' EXIT
export OPENCODE_SERVICE_FILE="$scratch/decoy"
printf 'decoy\n' >"$OPENCODE_SERVICE_FILE"
export YYLVA_NATIVE_API_KEY=raw-test-only-decoy
for check in native-provider remote-device opencode-team; do
  script="tools/verify-live/$check.sh"
  bash -n "$script"
  export YYLVA_VERIFY_CONFIG="$scratch/yylva-dev-$check.json"
  printf '{"profile":"production","target":{"sentinel":"raw-test-only-decoy"}}\n' >"$YYLVA_VERIFY_CONFIG"
  preview=$("$script")
  [[ $preview == "$("$script" --dry-run)" && $preview == *"$check"* ]]
  [[ $preview == *PREVIEW* && $preview == *PASS* && $preview == *FAIL* ]]
  [[ $preview != *raw-test* && $preview != *"$scratch"* ]]
  if printf 'verify %s\n' "$check" | "$script" --run >"$scratch/noninteractive" 2>&1; then
    echo "accepted a pipe for $check" >&2
    exit 1
  fi
  grep -q 'interactive terminal' "$scratch/noninteractive"
  if "$script" --run --dry-run >"$scratch/mixed" 2>&1; then exit 1; fi
  if printf 'no\n' | script -qec "$script --run" /dev/null >"$scratch/no"; then exit 1; fi
  grep -q 'declined, nothing started' "$scratch/no"
  if printf 'verify %s\n' "$check" | script -qec "$script --run" /dev/null >"$scratch/invalid"; then exit 1; fi
  grep -q 'private yylva-dev configuration' "$scratch/invalid"
  if grep -q raw-test-only-decoy "$scratch/"{invalid,no,noninteractive}; then exit 1; fi
  file=$(grep -oE "/tmp/yylva-dev-$check-[[:alnum:]]+[.]json" "$scratch/invalid")
  [[ -f $file && ! -L $file && -O $file && $(stat -c %a "$file") == 600 ]]
  grep -q '"result":"FAIL"' "$file"
  if grep -q raw-test-only-decoy "$file"; then exit 1; fi
  rm -- "$file"
done
[[ $(cat "$OPENCODE_SERVICE_FILE") == decoy ]]
echo 'Verification kit preview, TTY gates, redaction and isolated failure paths passed.'
