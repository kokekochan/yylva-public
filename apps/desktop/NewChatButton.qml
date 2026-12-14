import QtQuick
import QtQuick.Layouts

// The workspace and the standalone usage page share the same fresh-chat
// target. Only the visible, available one may take the keyboard shortcut.
TerminalButton {
  id: control
  text: "New chat"
  Accessible.name: "New chat"
  tooltipText: "New chat  Ctrl+N"
  flat: true
  horizontalPadding: compact ? 4 : 8
  contentItem: RowLayout {
    spacing: 6
    AlgizRune {
      objectName: "newChatRune"
      iconSize: 22
      color: control.theme.accent
    }
    TerminalText {
      text: "yylva_"
      theme: control.theme
      font.bold: true
      font.pixelSize: control.theme.type.subtitle
    }
  }
  Keys.onReturnPressed: click()
  Keys.onEnterPressed: click()
  Shortcut {
    sequence: "Ctrl+N"
    autoRepeat: false
    enabled: control.visible && control.enabled
    onActivated: control.click()
  }
}
