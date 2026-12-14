import QtQuick
import QtQuick.Controls.Basic as Controls

// The SVG can be cached across an appearance change. Let Qt tint its alpha
// mask at paint time, just like the marks on the usage screen.
Controls.Button {
  id: mark
  required property color accent
  property url source
  enabled: false
  focusPolicy: Qt.NoFocus
  padding: 0
  horizontalPadding: 0
  background: null
  Accessible.ignored: true
  display: Controls.AbstractButton.IconOnly
  icon.source: mark.source
  icon.color: mark.accent
  icon.width: 16
  icon.height: 16
}
