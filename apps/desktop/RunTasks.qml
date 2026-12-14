import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import "RunRows.js" as Rows
import "ThemeTokens.js" as Tokens

ListView {
  id: tasks
  required property var theme
  required property var run
  readonly property var chosen: model[currentIndex] || null
  property string expanded: ""
  model: run?.tasks || []
  clip: true
  activeFocusOnTab: true
  Accessible.name: "Task dependencies"
  boundsBehavior: Flickable.StopAtBounds
  spacing: 4
  ScrollBar.vertical: ScrollBar {}
  Keys.onReturnPressed: if (chosen) expand(currentIndex)
  Keys.onSpacePressed: if (chosen) expand(currentIndex)
  function expand(position) {
    currentIndex = position
    if (chosen) expanded = expanded === chosen.id ? "" : chosen.id
  }
  TerminalText {
    anchors.centerIn: parent
    theme: tasks.theme
    text: "No tasks yet"
    muted: true
    visible: !tasks.count
  }
  delegate: Rectangle {
    id: entry
    required property var modelData
    required property int index
    readonly property bool selected: tasks.currentIndex === index
    readonly property bool open: tasks.expanded === modelData.id
    width: tasks.width
    height: item.implicitHeight + 24
    color: selected ? tasks.theme.selection : mouse.containsMouse ? tasks.theme.hover : tasks.theme.panel
    border.color: selected && tasks.activeFocus ? tasks.theme.accent : tasks.theme.border
    Accessible.role: Accessible.ListItem
    Accessible.name: modelData.title + ", " + modelData.status
    Accessible.onPressAction: tasks.expand(index)
    ColumnLayout {
      id: item
      x: 12
      y: 12
      width: Math.max(0, parent.width - 24)
      spacing: Tokens.space.sm
      RowLayout {
        Layout.fillWidth: true
        TerminalText {
          theme: tasks.theme
          text: (entry.open ? "− " : "+ ") + entry.modelData.title
          font.bold: true
          Layout.fillWidth: true
          wrapMode: Text.Wrap
        }
        TerminalText {
          theme: tasks.theme
          text: Rows.label(entry.modelData.status)
          small: true
          color: tasks.theme.accent
        }
      }
      TerminalText {
        theme: tasks.theme
        Layout.fillWidth: true
        text: entry.modelData.id + (entry.modelData.depends?.length ?
          "  ←  " + entry.modelData.depends.join(", ") : "  ·  independent")
        muted: true
        small: true
        wrapMode: Text.Wrap
      }
      TerminalText {
        theme: tasks.theme
        Layout.fillWidth: true
        visible: entry.open
        lineHeight: 1.3
        wrapMode: Text.Wrap
        text: [entry.modelData.description, entry.modelData.files?.join(", "),
               entry.modelData.acceptance?.join("\n"), entry.modelData.result, entry.modelData.verdict,
               entry.modelData.error].filter(Boolean).join("\n\n")
      }
    }
    MouseArea {
      id: mouse
      anchors.fill: parent
      hoverEnabled: true
      onClicked: {
        tasks.forceActiveFocus()
        tasks.expand(entry.index)
      }
    }
  }
}
