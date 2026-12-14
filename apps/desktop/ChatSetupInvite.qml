import QtQuick
import QtQuick.Layouts

Rectangle {
  id: banner
  required property var appRoot
  readonly property var theme: appRoot.tokens
  color: theme.selection
  implicitHeight: 44
  RowLayout {
    anchors.fill: parent
    anchors.leftMargin: 12
    anchors.rightMargin: 8
    spacing: 8
    TerminalText {
      theme: banner.theme
      Layout.fillWidth: true
      Layout.minimumWidth: 0
      text: banner.width < 540 ? "Choose a chat provider" : "Choose where new chats start. You can also use /setup later."
      small: banner.width < 650
      wrapMode: Text.Wrap
      maximumLineCount: 2
    }
    TerminalButton {
      objectName: "configureChat"
      text: "Set up"
      Accessible.name: "Set up chat"
      theme: banner.theme
      compact: true
      onClicked: banner.appRoot.openChatSetup()
    }
    TerminalButton {
      objectName: "skipSetup"
      text: "Skip"
      theme: banner.theme
      tooltipText: "Use /setup whenever you want"
      compact: true
      flat: true
      onClicked: banner.appRoot.chatSetup.skip()
    }
  }
}
