import QtQuick
import QtQuick.Layouts

Rectangle {
  id: root
  required property var appRoot
  required property bool runsOnly
  readonly property var theme: appRoot.tokens
  readonly property bool narrow: width < 720
  readonly property bool chat: !appRoot.gitOpen && appRoot.managerView === "chat"
  readonly property bool inbox: !appRoot.gitOpen && appRoot.managerView === "inbox" && !runsOnly
  signal inboxRequested()
  signal runsRequested()

  implicitHeight: narrow ? 44 : 52
  color: theme.background

  component Tab: TerminalButton {
    theme: root.theme
    compact: true
    horizontalPadding: root.narrow ? 6 : 8
    accent: root.appRoot.accentColor
    flat: true
  }
  RowLayout {
    anchors.fill: parent
    anchors.leftMargin: root.narrow ? 4 : 8
    anchors.rightMargin: root.narrow ? 8 : 16
    spacing: root.narrow ? 4 : 8
    NewChatButton {
      objectName: "newChat"
      theme: root.theme
      compact: root.narrow
      onClicked: root.appRoot.resetChat()
    }
    Rectangle {
      Layout.leftMargin: 4
      Layout.rightMargin: 8
      Layout.preferredHeight: 20
      width: 1
      visible: !root.narrow
      color: root.theme.border
    }
    Tab {
      text: "Inbox"
      objectName: "inboxTab"
      selected: root.inbox
      tooltipText: "Inbox  Ctrl+1"
      onClicked: root.inboxRequested()
    }
    Tab {
      text: "Runs"
      objectName: "runsTab"
      selected: !root.appRoot.gitOpen && !root.inbox && !root.chat
      tooltipText: "All runs  Alt+1"
      onClicked: root.runsRequested()
    }
    Tab {
      text: "Chat"
      objectName: "chatTab"
      selected: root.chat
      tooltipText: "Return to chat  Ctrl+2"
      onClicked: root.appRoot.showChat()
    }
    Tab {
      objectName: "historyTab"
      text: "History"
      visible: root.width >= 580
      tooltipText: "Reopen a chat  Ctrl+H"
      onClicked: root.appRoot.openPalette("chats", "")
    }
    Tab {
      objectName: "changesTab"
      visible: root.width >= 482
      text: "Git"
      selected: root.appRoot.gitOpen
      tooltipText: "Git changes  Ctrl+3"
      onClicked: root.appRoot.gitOpen = !root.appRoot.gitOpen
    }
    Tab {
      objectName: "agentsTab"
      text: "Agents"
      visible: root.width >= 482
      tooltipText: "Agent usage  Ctrl+4"
      onClicked: root.appRoot.toggleAgents()
    }
    Item { Layout.fillWidth: true }
    TerminalButton {
      theme: root.theme
      compact: root.narrow
      text: root.width < 620 ? ">_" : root.width < 952 ? "Commands" : ">  Commands    Ctrl+Shift+P"
      Accessible.name: "Command palette"
      tooltipText: "Search commands, models and chats  Ctrl+Shift+P"
      objectName: "openCommands"
      onClicked: root.appRoot.openPalette("all", "")
    }
    TerminalButton {
      theme: root.theme
      accent: root.appRoot.accentColor
      primary: true
      compact: root.narrow
      objectName: "newAction"
      text: root.width < 580 ? "+ Run" : "+ New run"
      Accessible.name: "New run"
      tooltipText: "New run  Ctrl+Shift+O"
      onClicked: root.appRoot.openOrchestrator("", "")
    }
  }
  Rectangle {
    width: parent.width
    height: 1
    anchors.bottom: parent.bottom
    color: root.theme.border
  }
}
