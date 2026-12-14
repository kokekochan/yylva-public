#!/usr/bin/env bash
# Run the packaged desktop on a private, offscreen Qt Quick stage.
set -euo pipefail
umask 077
capture=
fixture=
while (($#)); do
    case "$1" in
      --capture) capture=$(realpath -m -- "$2"); shift 2 ;;
      --fixture) fixture=$(realpath -e -- "$2"); shift 2 ;;
      *) echo "usage: $0 [--capture DIR] [--fixture TEST.qml]" >&2; exit 2 ;;
    esac
done
cd "$(dirname "$0")/../.."
scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT
runner=${QMLTESTRUNNER:-qmltestrunner}
if [[ -z "${QMLTESTRUNNER:-}" ]] && command -v yylva-qmltest >/dev/null; then
    runner=yylva-qmltest
fi
stage="$scratch/stage"
mkdir "$stage"
cp -R tests/qt-desktop/{*.qml,Quickshell,qs} "$stage/"
cp tests/qt-tray/qs/Commons/Border.qml "$stage/qs/Commons/"
tools/stage-qml "$stage/plugins"
{
    printf 'var strings = '
    cat "$stage/plugins/yylva/i18n/en.json"
} > "$stage/qs/Commons/English.js"
# Model the installed launcher rather than exposing qs globally. Both plugins
# import the host through links, including the desktop's nested agents/Panel.qml.
mv "$stage/qs" "$scratch/shell"
for plugin in yylva yylva.agents; do
    mkdir "$stage/plugins/$plugin/qs"
    for module in Commons Ui; do
        ln -s "$scratch/shell/$module" "$stage/plugins/$plugin/qs/$module"
    done
done
input=$stage
if [[ -n $fixture ]]; then
    input=$stage/tst_Fixture.qml
    cp -- "$fixture" "$input"
fi
mkdir "$scratch"/{runtime,shots,home,config,state,cache,data}
(
    cd "$scratch/shots"
    env -i PATH="$PATH" LANG=C.UTF-8 HOME="$scratch/home" \
        QML2_IMPORT_PATH="$stage/plugins/yylva" \
        XDG_RUNTIME_DIR="$scratch/runtime" XDG_CONFIG_HOME="$scratch/config" \
        XDG_STATE_HOME="$scratch/state" XDG_CACHE_HOME="$scratch/cache" \
        XDG_DATA_HOME="$scratch/data" YYLVA_NO_AUTOSTART=1 QT_SCALE_FACTOR=1 \
        QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software QT_QUICK_CONTROLS_STYLE=Basic \
        "$runner" -input "$input" -import "$stage"
) 2>&1 | tee "$scratch/result"
if grep -Eq '^(file://|QWARN |QCRITICAL |qt\.(quick|qml))' "$scratch/result"; then
    echo "Unexpected Qt diagnostics in the desktop fixture" >&2
    exit 1
fi
if [[ -n $capture ]]; then
    mkdir -p -- "$capture"
    cp -- "$scratch/shots"/*.png "$capture/"
fi
