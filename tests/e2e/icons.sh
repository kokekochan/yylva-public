#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

# Keep the real theme, Hyprland session and installed assets out of the test.
mkdir -p "$tmp"/{home,run,bin,assets,state/omarchy/current/theme,config/omarchy/icons/test}
cp -- "${1:-${CARGO_TARGET_DIR:-target}/debug/yylva}" "$tmp/bin/yylva"
printf '%s\n' '<svg><path fill="#123456" stroke="currentColor"/></svg>' > "$tmp/assets/gpt.svg"
printf '%s\n' test > "$tmp/state/omarchy/current/icons.name"
cat > "$tmp/bin/hyprctl" <<'STUB'
#!/bin/sh
set -eu
test "$#" = 2 && test "$1" = eval || exit 2
printf '%s\n' "$2" > "$XDG_CONFIG_HOME/received-rule"
STUB
chmod 700 "$tmp/bin/hyprctl"
theme="$tmp/state/omarchy/current/theme/colors.toml"
printf '%s\n' 'accent = "#CB1823"' > "$theme"

icons() {
    local profile=$1 base=$tmp
    shift
    if [[ $profile == development ]]; then base="$tmp/dev"; fi
    env -i HOME="$tmp/home" PATH="$tmp/bin" YYLVA_PROFILE="$profile" HYPRLAND_INSTANCE_SIGNATURE=fixture \
        XDG_CONFIG_HOME="$base/config" XDG_STATE_HOME="$base/state" \
        XDG_CACHE_HOME="$base/cache" XDG_DATA_HOME="$tmp/data" XDG_RUNTIME_DIR="$tmp/run" \
        YYLVA_ASSET_DIR="$tmp/assets" /bin/sh packaging/linux/yylva-theme-hook "$@"
}

standard="$tmp/data/icons/hicolor/scalable/apps"
rule="$tmp/config/hypr/yylva.lua"
icons production
for dir in "$standard" "$tmp/state/omarchy/current/icons" "$tmp/config/omarchy/icons/test"; do
    grep -Fq 'stroke="#5eea8c"' "$dir/yylva.svg"
    cmp "$dir/yylva.svg" "$dir/holmgang.svg"
done
grep -Fq 'class = "^(yylva|(org[.]omarchy[.])?yylva-terminal)$"' "$rule"
pattern=$(sed -n 's/.*class = "\([^"]*\)".*/\1/p' "$rule")
for id in yylva yylva-terminal org.omarchy.yylva-terminal; do [[ $id =~ $pattern ]]; done
for id in kitty foot yylva-terminal-copy org.omarchy.yylva; do [[ ! $id =~ $pattern ]]; done
grep -Fq 'border_color = "rgb(5eea8c)"' "$rule"
grep -Fq 'border_size = 2' "$rule"
tail -n 1 "$rule" | cmp - "$tmp/config/received-rule"
grep -Fq 'fill="#5eea8c" stroke="#5eea8c"' "$tmp/cache/yylva/icons/openai-5eea8c.svg"
cp "$standard/yylva.svg" "$tmp/green.svg"
cp "$rule" "$tmp/green.lua"

icons production --color 91AAFF
grep -Fq 'openai-91aaff.svg' "$tmp/state/yylva/icon-map.json"
grep -Fq 'fill="#91aaff" stroke="#91aaff"' "$tmp/cache/yylva/icons/openai-91aaff.svg"
cmp "$tmp/green.svg" "$standard/yylva.svg"
cmp "$tmp/green.svg" "$standard/holmgang.svg"
cmp "$tmp/green.lua" "$rule"
printf '%s\n' 'accent = "#12345é"' > "$theme"
icons production
grep -Fq 'openai-5eea8c.svg' "$tmp/state/yylva/icon-map.json"
cmp "$tmp/green.svg" "$standard/yylva.svg"
cmp "$tmp/green.lua" "$rule"

icons development --color '#123AbC'
cmp "$tmp/green.svg" "$standard/yylva-dev.svg"
grep -Fq 'openai-123abc.svg' "$tmp/dev/state/yylva/icon-map.json"
grep -Fq 'openai-5eea8c.svg' "$tmp/state/yylva/icon-map.json"
[[ ! -e $tmp/dev/config/hypr/yylva.lua ]]
[[ ! -e $tmp/dev/config/received-rule ]]
[[ ! -e $tmp/dev/state/omarchy/current/icons/holmgang.svg ]]
[[ ! -e $tmp/dev/state/omarchy/current/icons/yylva.svg ]]
cmp "$tmp/green.lua" "$rule"

# The same explicit preference must reach the launcher, task icon, every
# terminal window class, and provider marks without crossing profiles.
prefs="$tmp/state/omarchy/agentchat/state.json"
printf '%s\n' '{"themeMode":"system","resolvedAccent":"111eee"}' > "$prefs"
printf '%s\n' 'accent = "#CB1823"' > "$theme"
icons production
for id in yylva holmgang yylva-terminal org.omarchy.yylva-terminal; do
    grep -Fq 'stroke="#cb1823"' "$standard/$id.svg"
    ! grep -Fq '5eea8c' "$standard/$id.svg"
done
grep -Fq 'border_color = "rgb(cb1823)"' "$rule"
grep -Fq 'openai-cb1823.svg' "$tmp/state/yylva/icon-map.json"
printf '%s\n' '{"themeMode":"custom","resolvedAccent":"A06CFF"}' > "$prefs"
icons production
grep -Fq 'stroke="#a06cff"' "$standard/yylva.svg"
grep -Fq 'border_color = "rgb(a06cff)"' "$rule"
icons production --theme-accent F07D38
grep -Fq 'stroke="#f07d38"' "$standard/yylva.svg"
grep -Fq 'border_color = "rgb(f07d38)"' "$rule"
if icons production --theme-accent 'invalid' 2>/dev/null; then exit 1; fi
grep -Fq 'border_color = "rgb(f07d38)"' "$rule"
printf '%s\n' '{"themeMode":"yylva-green","resolvedAccent":"cb1823"}' > "$prefs"
icons production
cmp "$tmp/green.svg" "$standard/yylva.svg"
cmp "$tmp/green.lua" "$rule"
