#!/usr/bin/env bash
# Test only a trusted, freshly built local candidate. Never install it.
set -euo pipefail
umask 077
export LC_ALL=C
unset TAR_OPTIONS GZIP
[[ $# == 1 ]] || { echo "usage: $0 TRUSTED_OUTPUT_DIRECTORY" >&2; exit 2; }
dist=$(cd -- "$1" && pwd -P)
cd "$(dirname "$0")/../.."
root=$PWD
node --test tests/e2e/release-sbom.mjs
revision=$(git rev-parse --verify HEAD)
if tools/release-artifact --check "$dist" >/dev/null 2>&1; then
  echo "Packaging must refuse an existing destination." >&2
  exit 1
fi
archive=yylva-x86_64-unknown-linux-gnu.tar.gz
bom=yylva-x86_64-unknown-linux-gnu.cdx.json
scratch=$(mktemp -d)
pid=
cleanup() {
  if [[ -n $pid ]]; then
    kill -TERM "$pid" 2>/dev/null || true
    wait "$pid" || true
  fi
  rm -rf -- "$scratch"
}
trap cleanup EXIT
mkdir "$scratch"/{unpacked,home,runtime,state,cache,config,data}
payload="$scratch/unpacked"
git show "$revision:Cargo.lock" > "$scratch/expected.lock"

# Staged and unstaged changes can cancel out when comparing HEAD directly to
# the working tree. Exercise this with a private index and no working edits.
(
  export GIT_INDEX_FILE="$scratch/index"
  git read-tree "$revision"
  git update-index --cacheinfo "100644,$(git rev-parse "$revision:NOTICE"),LICENSE"
  if CARGO_HOME="$scratch/empty" tools/release-artifact "$scratch/dirty" > "$scratch/refusal" 2>&1; then
    echo "Packaging must refuse a dirty index." >&2
    exit 1
  fi
  grep -Fxq 'Commit tracked changes before building HEAD.' "$scratch/refusal"
  [[ ! -e $scratch/dirty ]]
)

cd "$dist"
sha256sum "$archive" "$bom" CONTENTS | cmp - SHA256SUMS
tar -tzf "$archive" | cmp - CONTENTS
tar --numeric-owner -tvzf "$archive" | awk '$1 !~ /^[-d]/ || $2 != "0/0" {exit 1}'
if grep -Eq '(^[^.]|^\.[^/]|(^|/)\.\.(/|$)|/\.env|/secret\.json$|\.(pyc?|db|sqlite|log)$)' CONTENTS; then
  echo "Unexpected path in archive." >&2
  exit 1
fi
tar --no-same-owner -xzf "$archive" -C "$payload"
cmp "$scratch/expected.lock" "$payload/share/yylva/doc/Cargo.lock"
(
  cd "$payload"
  printf 'profile=production\nmode=release\n' | cmp - receipt
  find . -type f ! -path ./SHA256SUMS -printf '%P\0' |
    xargs -0 sha256sum | sort | cmp - <(sort SHA256SUMS)
  for name in yylva yylva-d yylva-tui; do
    [[ -x bin/$name && -x libexec/$name ]]
  done
  for module in yylva yylva.agents yylva/agents; do
    dir=share/yylva/qml/$module
    [[ -s $dir/Panel.qml && -s $dir/shared/YylvaClient.qml ]]
    cmp "$dir/shared/YylvaClient.qml" share/yylva/qml/yylva/shared/YylvaClient.qml
  done
  for item in qml/yylva/App.qml qml/yylva/bin/yylva-app packaging/yylva-d.service.in \
    doc/LICENSE doc/NOTICE doc/THIRD_PARTY_NOTICES.md doc/Cargo.lock; do
    [[ -s share/yylva/$item ]]
  done
)

digest() { sha256sum "$1" | cut -d' ' -f1; }
jq -e --arg rev "$revision" --arg archive "$(digest "$archive")" \
  --arg lock "$(digest "$payload/share/yylva/doc/Cargo.lock")" '
  ([.metadata.component, .components[]] | map(."bom-ref") | sort) as $refs |
  .bomFormat == "CycloneDX" and .specVersion == "1.6" and
  .metadata.component.hashes == [{alg: "SHA-256", content: $archive}] and
  any(.metadata.properties[]; .name == "yylva:git:revision" and .value == $rev) and
  any(.metadata.properties[]; .name == "yylva:cargo:lock-sha256" and .value == $lock) and
  ($refs | unique) == $refs and (.dependencies | map(.ref) | sort) == $refs and
  all(.dependencies[].dependsOn[]; . as $ref | $refs | index($ref) != null) and
  all(.components[]; .licenses[0].expression and .version and .name != "xtask") and
  all(.components[] | select(.purl | startswith("pkg:cargo/"));
      .hashes[0].alg == "SHA-256" and (.hashes[0].content | test("^[0-9a-f]{64}$"))) and
  any(.components[]; .name == "ratatui") and any(.components[]; .name == "libsqlite3-sys")
' "$bom" >/dev/null
for name in yylva yylva-d yylva-tui; do
  jq -e --arg path "libexec/$name" --arg sha "$(digest "$payload/libexec/$name")" '
    any(.components[];
      any(.properties[]?; .name == "yylva:binary" and .value == $path) and
      .hashes == [{alg: "SHA-256", content: $sha}])
  ' "$bom" >/dev/null
done
version=$(jq -er '.metadata.component.version' "$bom")

# The process receives no ambient provider, device, proxy or service settings.
sandbox=(env -i PATH="$PATH" LANG=C.UTF-8 HOME="$scratch/home"
  XDG_RUNTIME_DIR="$scratch/runtime" XDG_STATE_HOME="$scratch/state"
  XDG_CONFIG_HOME="$scratch/config" XDG_CACHE_HOME="$scratch/cache" XDG_DATA_HOME="$scratch/data"
  OPENCODE_SERVICE_FILE="$scratch/absent" YYLVA_OPENCODE_READ_ONLY=1
  YYLVA_SUPERVISE_OPENCODE=0 YYLVA_NO_AUTOSTART=1)
cd "$scratch"
[[ $("${sandbox[@]}" "$payload/bin/yylva" --version) == "yylva $version" ]]
[[ $("${sandbox[@]}" "$payload/bin/yylva-tui" --version) == "yylva-tui $version" ]]
file="$scratch/runtime/yylva/daemon.json"
[[ $(timeout 10 "${sandbox[@]}" "$payload/bin/yylva-d" --version) == "yylva-d $version (protocol 10)" ]]
timeout 10 "${sandbox[@]}" "$payload/bin/yylva-d" --help > daemon-help
grep -Fq 'Usage: yylva-d' daemon-help
[[ ! -e $file && -z $(find "$scratch/state" -mindepth 1 -print -quit) ]]
"${sandbox[@]}" "$payload/bin/yylva-d" > "$scratch/daemon.log" 2>&1 &
pid=$!
for _ in {1..100}; do
  if [[ -s $file ]]; then break; fi
  kill -0 "$pid"
  sleep 0.1
done
[[ -s $file && $(stat -c %a "$file") == 600 ]]
timeout 15 "${sandbox[@]}" "$payload/bin/yylva" status --json |
  jq -e --arg version "$version" '
    .product == "yylva_" and .version == $version and .protocol == 10 and
    .status == "ok" and .database == "ok" and .backend == "none"
  ' >/dev/null
kill -TERM "$pid"
for _ in {1..100}; do
  if ! kill -0 "$pid" 2>/dev/null; then break; fi
  sleep 0.1
done
if kill -0 "$pid" 2>/dev/null; then
  kill -KILL "$pid" 2>/dev/null || true
  echo "Test daemon did not stop after SIGTERM." >&2
  exit 1
fi
wait "$pid"
pid=
[[ ! -e $file ]]
# Reuse the PTY walkthrough unchanged. Its debug lookup resolves to the
# extracted release binaries here. Do not copy a build from the checkout.
ln -s "$payload/libexec" "$scratch/debug"
CARGO_TARGET_DIR="$scratch" bash "$root/tests/e2e/first-run.sh"
echo "Archive contents, payload checksums, SBOM graph and isolated daemon smoke passed."
