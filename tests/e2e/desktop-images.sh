#!/usr/bin/env bash
# The development wrapper must use its own TUI before connecting to any daemon.
set -euo pipefail
umask 077
bin=$(realpath "$1")
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
mkdir "$tmp"/{home,run,bin}
# A copied development launcher can be reached through the yylva-dev alias.
ln -s "$bin/yylva" "$tmp/bin/yylva-dev"
pixel=iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=
printf %s "$pixel" | base64 -d > "$tmp/home/tiny pixel.PNG"
printf 'text/plain\nimage/png\n' > "$tmp/home/types"
cat > "$tmp/bin/wl-paste" <<'STUB'
#!/usr/bin/env bash
set -euo pipefail
[[ "$XDG_RUNTIME_DIR" == "$(dirname "$HOME")/run/yylva-dev" ]]
[[ "$WAYLAND_DISPLAY" == "$(dirname "$HOME")/run/wayland-example" ]]
echo "$*" >> "$HOME/requests"
case "$*" in
  --list-types) cat "$HOME/types" ;;
  "--no-newline --type image/png") cat "$HOME/tiny pixel.PNG" ;;
  *) exit 2 ;;
esac
STUB
chmod 700 "$tmp/bin/wl-paste"
run=(env -i "PATH=$tmp/bin:/usr/bin:/bin" "HOME=$tmp/home" "XDG_RUNTIME_DIR=$tmp/run"
  WAYLAND_DISPLAY=wayland-example YYLVA_NO_AUTOSTART=1 YYLVA_DEDICATED_FOOT=1)
read_image() {
  local name=$1
  shift
  "${run[@]}" yylva-dev tui "$@" </dev/null > "$tmp/out"
  jq -es --arg name "$name" --arg pixel "$pixel" '
    length == 1 and .[0] == {
      bytes:68, mime:"image/png",
      file:{name:$name, uri:("data:image/png;base64,"+$pixel), source:{type:"inline"}}
    }' "$tmp/out" > /dev/null
}
reject() {
  if "${run[@]}" yylva-dev tui "$@" </dev/null > "$tmp/out" 2>"$tmp/error"; then
    echo "Unexpected image read" >&2
    exit 1
  fi
  [[ ! -s "$tmp/out" && -s "$tmp/error" ]]
  ! grep -Fq 'private bytes' "$tmp/error"
}
read_image clipboard.png --clipboard-image
read_image "tiny pixel.PNG" --image-file "$tmp/home/tiny pixel.PNG"
ln -s "$tmp/home/tiny pixel.PNG" "$tmp/home/link.png"
reject --image-file "$tmp/home/link.png"
reject --clipboard-image --dashboard
reject --image-file "$tmp/home/tiny pixel.PNG" --clipboard-image
printf 'text/plain\n' > "$tmp/home/types"
reject --clipboard-image
printf 'image/png\n' > "$tmp/home/types"
printf 'private bytes' > "$tmp/home/tiny pixel.PNG"
reject --clipboard-image
reject --image-file "$tmp/home/tiny pixel.PNG"
truncate -s 1048577 "$tmp/home/tiny pixel.PNG"
reject --image-file "$tmp/home/tiny pixel.PNG"
reject --clipboard-image
# An accidental interactive invocation must not access the clipboard.
if "${run[@]}" script -qec 'exec yylva-dev tui --clipboard-image' /dev/null </dev/null >"$tmp/tty"; then exit 1; fi
grep -Fq 'requires a pipe' "$tmp/tty"
printf '%s\n' --list-types '--no-newline --type image/png' --list-types --list-types \
  '--no-newline --type image/png' --list-types '--no-newline --type image/png' | cmp - "$tmp/home/requests"
[[ ! -e "$tmp/run/yylva/daemon.json" && ! -e "$tmp/run/yylva-dev/yylva/daemon.json" ]]
echo "Desktop images passed with bounded synthetic clipboard and local file input."
