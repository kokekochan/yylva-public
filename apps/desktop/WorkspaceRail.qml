import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import "RunRows.js" as Rows
import "ThemeTokens.js" as Tokens

// This rail only scopes the list. Workspace navigation lives in the header.
ColumnLayout {
  id: rail
  required property var appRoot
  required property var inbox
  readonly property var theme: appRoot.tokens
  readonly property var counts: {
    const counts = Object.create(null)
    for (const row of inbox.allRows) {
      const path = row.run?.workspace
      if (path) counts[path] = (counts[path] || 0) + 1
    }
    return counts
  }
  signal filterPicked()
  spacing: 4

  function focusProjects() {
    projects.currentIndex = Math.max(0, projects.model.indexOf(inbox.project))
    projects.forceActiveFocus(Qt.ShortcutFocusReason)
  }

  function choose(index) {
    if (index < 0 || index >= projects.count) return
    const path = projects.model[index]
    inbox.project = inbox.project === path ? "" : path
    filterPicked()
  }

  component RailButton: TerminalButton {
    id: command
    theme: rail.theme
    flat: true
    Layout.fillWidth: true
    Layout.preferredHeight: 34
    property string count: ""
    contentItem: RowLayout {
      TerminalText {
        theme: rail.theme
        Layout.fillWidth: true
        text: command.text
        elide: Text.ElideMiddle
        color: command.selected ? rail.theme.accent : rail.theme.foreground
        font.bold: command.selected
      }
      TerminalText {
        theme: rail.theme
        text: command.count
        color: command.selected ? rail.theme.accent : rail.theme.muted
        small: true
      }
    }
  }

  TerminalText {
    Layout.leftMargin: Tokens.space.md
    Layout.topMargin: Tokens.space.sm
    Layout.bottomMargin: Tokens.space.sm
    theme: rail.theme
    muted: true
    font.pixelSize: Tokens.type.small
    font.bold: true
    font.letterSpacing: 0.8
    text: "PROJECTS"
  }
  ListView {
    id: projects
    objectName: "projectList"
    Layout.fillWidth: true
    Layout.fillHeight: true
    model: [""].concat(rail.inbox.projects)
    activeFocusOnTab: true
    clip: true
    spacing: 4
    Accessible.name: "Filter by project"
    ScrollBar.vertical: ScrollBar {}
    Keys.onReturnPressed: rail.choose(currentIndex)
    Keys.onEnterPressed: rail.choose(currentIndex)
    Keys.onEscapePressed: rail.filterPicked()
    delegate: RailButton {
      id: project
      required property string modelData
      required property int index
      width: projects.width
      height: 34
      text: modelData ? Rows.project(modelData) : "All projects"
      count: String(modelData ? rail.counts[modelData] || 0 : rail.inbox.allRows.length)
      tooltipText: modelData ? modelData.replace(/&/g, "&amp;").replace(/</g, "&lt;") : "Show every project"
      Accessible.name: (modelData || text) + ", " + count + " items"
      focusPolicy: Qt.NoFocus
      selected: rail.inbox.project === modelData
      onClicked: rail.choose(index)
      Rectangle {
        anchors.fill: parent
        color: "transparent"
        visible: projects.activeFocus && project.ListView.isCurrentItem
        border.color: rail.theme.foreground
      }
    }
  }
  Rectangle {
    Layout.fillWidth: true
    Layout.bottomMargin: 4
    color: rail.theme.border
    implicitHeight: 1
  }
  RailButton {
    text: "Terminal"
    count: ">_"
    tooltipText: "Launch Yylva in a terminal  Ctrl+Alt+T"
    onClicked: rail.appRoot.openYylvaTerminal()
  }
  RailButton {
    objectName: "openChatSetup"
    visible: !rail.appRoot.chatSetup.invite || rail.inbox.runsOnly
    text: "Chat setup"
    tooltipText: "Configure a chat provider  /setup"
    onClicked: rail.appRoot.openChatSetup()
  }
  RailButton {
    text: "Appearance"
    tooltipText: "Choose theme"
    onClicked: rail.appRoot.openPalette("commands", "theme")
  }
}
