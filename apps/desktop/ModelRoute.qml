import QtQuick
import "ThemeTokens.js" as Tokens

// Keep the serving provider visible when a long model name or narrow window
// leaves too little room for a second column. The full wire key is available
// on the parent control and in the picker's detail line.
Item {
  id: root
  required property string label
  required property string route
  property var theme: Tokens.yylvaGreen
  property color accent: theme.accent
  property bool current: false
  property bool small: false
  readonly property bool stacked: !!route && modelName.implicitWidth + source.implicitWidth + theme.space.lg > width
  implicitHeight: stacked ? theme.density.normal.row : theme.density.compact.control
  implicitWidth: modelName.implicitWidth + (route ? source.implicitWidth + theme.space.lg : 0)

  TerminalText {
    id: modelName
    objectName: "routeModel"
    width: root.stacked || !source.visible ? root.width : Math.max(0, source.x - root.theme.space.sm)
    height: root.stacked ? root.height / 2 : root.height
    text: root.label
    theme: root.theme
    small: root.small
    color: root.current ? root.accent : theme.foreground
    elide: Text.ElideMiddle
  }

  TerminalText {
    id: source
    objectName: "routeProvider"
    visible: !!text
    text: root.route
    width: root.stacked ? root.width : Math.min(root.width, implicitWidth)
    height: root.stacked ? root.height / 2 : root.height
    x: root.stacked ? 0 : root.width - width
    y: root.stacked ? root.height / 2 : 0
    theme: root.theme
    small: true
    color: root.accent
    elide: Text.ElideMiddle
  }
}
