#!/usr/bin/env bash
# Exercise real Qt Quick components without loading an installed shell or plugin.
set -euo pipefail
cd "$(dirname "$0")/../.."
scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT
runner=${QMLTESTRUNNER:-qmltestrunner}
if [[ -z "${QMLTESTRUNNER:-}" ]] && command -v yylva-qmltest >/dev/null; then
  runner=yylva-qmltest
fi
export HOME="$scratch" XDG_RUNTIME_DIR="$scratch" QT_QPA_PLATFORM=offscreen
export QT_QUICK_BACKEND=software QT_QUICK_CONTROLS_STYLE=Basic
"$runner" -input tests/qml
tools/stage-qml "$scratch/plugins"
cp tests/qml/stubs/ClientWire.qml "$scratch/plugins/yylva/tst_ClientWire.qml"
"$runner" -input "$scratch/plugins/yylva/tst_ClientWire.qml" -import "$PWD/tests/qml/stubs"
cp -R tests/qt-tray "$scratch/tray"
cp apps/desktop/{BarWidget.qml,YylvaBarButton.qml,YylvaPopup.qml,YylvaRim.qml,AlgizRune.qml,ThemeTokens.js} "$scratch/tray/widget/"
"$runner" -input "$scratch/tray/tst_Tray.qml" -import "$scratch/tray"
bash tests/e2e/qt-desktop.sh
