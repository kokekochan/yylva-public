#!/usr/bin/env bash
# Drive the documented first run. A transcript never leaves the scratch root.
set -euo pipefail
umask 077
cd "$(dirname "$0")/../.."
scratch=$(mktemp -d)
job=
cleanup() {
  if [[ -n $job ]]; then
    kill "$job" 2>/dev/null || true
    wait "$job" 2>/dev/null || true
  fi
  rm -rf -- "$scratch"
}
trap cleanup EXIT
mkdir "$scratch"/{tmp,home}
tools/try-yylva --help | grep -q 'disposable Git repository'
if tools/try-yylva </dev/null > "$scratch/redirected" 2>&1; then
  echo 'The interactive walkthrough accepted piped input.' >&2
  exit 1
fi
grep -q 'in a terminal' "$scratch/redirected"
mkfifo "$scratch/keys"
exec 8<>"$scratch/keys"
screen=$scratch/screen
env -i HOME="$scratch/home" TMPDIR="$scratch/tmp" PATH=/usr/bin:/bin \
  CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-"$PWD/target"}" TERM=xterm-256color LANG=C.UTF-8 \
  timeout --kill-after=4s 90s script --quiet --flush --return --echo never \
  --command 'stty cols 116 rows 32 && exec tools/try-yylva' /dev/null <&8 > "$screen" 2>&1 &
job=$!
seen() {
  for _ in {1..300}; do
    if [[ $(grep -aFo "$1" "$screen" | wc -l) -ge ${2:-1} ]]; then return 0; fi
    kill -0 "$job" || break
    sleep 0.1
  done
  echo "Walkthrough did not show $1" >&2
  return 1
}
seen 'Update proof.txt'
printf '\r' >&8
seen 'Awaiting approval'
seen 'file contains after'
printf a >&8
seen 'Enter confirm'
printf '\r' >&8
# A terminal redraw can reuse unchanged cells in the word "Done".
# Observe the durable run state through the private fixture instead.
shopt -s nullglob
roots=("$scratch"/tmp/tmp.*/authorized)
[[ ${#roots[@]} == 1 ]]
project=${roots[0]%/authorized}
id=$(cat "${roots[0]}")
for _ in {1..250}; do
  status=$(env -i HOME="$project/home" PATH=/usr/bin:/bin XDG_RUNTIME_DIR="$project/run" \
    YYLVA_NO_AUTOSTART=1 "${CARGO_TARGET_DIR:-"$PWD/target"}/debug/yylva" run show "$id" --json |
    jq -er .status)
  case $status in done|failed|cancelled) break ;; esac
  sleep 0.1
done
[[ $status == done ]] || { echo "Expected a finished test run, got $status" >&2; exit 1; }
printf rv >&8
seen 'No reviews'
printf n >&8
seen 'Changed files (1)'
seen '1 file · 0 comments · tree'
seen '+ after'
printf a >&8
seen 'Approve · 1 file?'
printf '\r' >&8
seen 'A apply'
proof=$project/project/proof.txt
[[ $(cat "$proof") == before ]]
printf A >&8
seen 'Apply to workspace'
printf '\r' >&8
seen 'u undo'
[[ $(cat "$proof") == after ]]
printf u >&8
seen 'Undo in workspace'
printf '\r' >&8
seen 'A apply' 2
[[ $(cat "$proof") == before ]]
printf qqq >&8
wait "$job"
job=
grep -q 'Walkthrough closed' "$screen"
[[ -z $(find "$scratch/tmp" -mindepth 1 -print -quit) ]]
echo 'First run passed with keyboard approval, exact application, undo and cleanup.'
