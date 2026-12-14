import QtQuick
import QtQuick.Controls.Basic as Controls
import qs.Commons

// Use Qt's icon tinting for the same monochrome mark in hardware and
// software rendering. Unknown collectors get an initial, never a path
// derived from an arbitrary record outside the bundled asset set.
Item {
  id: mark
  required property var panel
  property var provider
  property int size: Style.space(20)
  readonly property string assetId: provider ? String(provider.iconId || provider.providerId || "") : ""
  readonly property bool bundled: [
    "ace-step", "agy", "alibaba", "bfl", "claude", "codex", "copilot", "cursor",
    "deepseek", "devin", "fireworks", "grok", "grokbot", "hermes", "kimchi",
    "kimi", "local", "minimax", "muse", "nvidia", "ollama", "opencode",
    "openrouter", "qwen", "stability", "synthetic", "tencent", "thinkingmachines",
    "vibe", "zai"
  ].indexOf(assetId) >= 0
  implicitWidth: size
  implicitHeight: size
  Accessible.ignored: true

  Controls.Button {
    visible: mark.bundled
    anchors.fill: parent
    enabled: false
    focusPolicy: Qt.NoFocus
    padding: 0
    horizontalPadding: 0
    background: null
    Accessible.ignored: true
    display: Controls.AbstractButton.IconOnly
    icon.source: mark.bundled ? Qt.resolvedUrl("assets/" + mark.assetId + ".svg") : ""
    icon.width: mark.size
    icon.height: mark.size
    icon.color: mark.panel.accent
  }

  Text {
    visible: !mark.bundled
    anchors.centerIn: parent
    textFormat: Text.PlainText
    text: mark.provider && mark.provider.more ? "+" : mark.assetId.charAt(0).toUpperCase() || "_"
    color: mark.panel.accent
    font.family: mark.panel.fontFamily
    font.pixelSize: Style.font.body
    font.bold: true
  }
}
