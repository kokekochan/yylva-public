import QtQuick
import QtQuick.Controls
import "ThemeTokens.js" as Tokens

TextField {
  id: control
  property var theme: Tokens.yylvaGreen
  property color accent: theme.accent
  property bool compact: false
  Accessible.name: placeholderText
  implicitHeight: compact ? theme.density.compact.control : theme.density.normal.control
  leftPadding: theme.space.sm
  rightPadding: theme.space.sm
  topPadding: 0
  bottomPadding: 0
  font.family: theme.fontFamily
  font.pixelSize: compact ? theme.type.label : theme.type.body
  color: theme.foreground
  placeholderTextColor: theme.muted
  selectionColor: accent
  selectedTextColor: Tokens.ink(accent)
  background: Rectangle {
    color: control.theme.panel
    border.color: control.activeFocus ? control.accent : control.theme.border
    border.width: 1
  }
}
