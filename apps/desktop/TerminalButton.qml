import QtQuick
import QtQuick.Controls
import "ThemeTokens.js" as Tokens

Button {
  id: control
  property var theme: Tokens.yylvaGreen
  property color accent: theme.accent
  property bool primary: false
  property bool danger: false
  property bool selected: false
  property bool compact: false
  property string tooltipText: ""
  readonly property var sizeSpec: compact ? theme.density.compact : theme.density.normal

  Accessible.name: text
  Accessible.description: tooltipText
  Accessible.checked: selected
  ToolTip.visible: tooltipText !== "" && (hovered || visualFocus)
  ToolTip.text: tooltipText
  ToolTip.delay: 500
  focusPolicy: Qt.StrongFocus
  hoverEnabled: true
  implicitHeight: sizeSpec.control
  implicitWidth: implicitContentWidth + leftPadding + rightPadding
  horizontalPadding: sizeSpec.padding
  verticalPadding: 0
  opacity: enabled ? 1 : 0.52
  font.family: theme.fontFamily
  font.pixelSize: compact ? theme.type.label : theme.type.body
  font.bold: primary || selected

  contentItem: Text {
    textFormat: Text.PlainText
    text: control.text
    font: control.font
    color: control.primary ? Tokens.ink(control.accent)
      : control.selected || control.hovered || control.visualFocus ? control.accent
      : control.danger ? control.theme.danger : control.theme.foreground
    horizontalAlignment: Text.AlignHCenter
    verticalAlignment: Text.AlignVCenter
    elide: Text.ElideRight
  }

  background: Rectangle {
    radius: control.theme.radius.control
    color: control.primary ? (control.down ? Qt.darker(control.accent, 1.12) : control.accent)
      : control.down || control.selected ? control.theme.selection
      : control.hovered || control.visualFocus ? control.theme.hover
      : control.flat ? "transparent" : control.theme.panel
    border.width: control.visualFocus ? 2 : 1
    border.color: control.visualFocus && control.primary ? control.theme.foreground
      : control.visualFocus || control.hovered || control.selected ? control.accent
      : control.flat || control.primary ? "transparent" : control.theme.border
    Behavior on color { ColorAnimation { duration: Tokens.motion.hover; easing.type: Tokens.motion.easing } }
  }
}
