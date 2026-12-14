import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import "RunRows.js" as Rows
import "ThemeTokens.js" as Tokens

Rectangle {
  id: root
  required property var store
  required property var theme
  property bool dense: false
  property bool previewVisible: true
  property string runId: ""
  readonly property bool small: width < 500
  property bool projectRailVisible: false
  signal openRow(var row)
  signal previewRequested()
  signal chat()
  color: dense ? theme.background : theme.surface

  function openFilter() {
    filter.forceActiveFocus(Qt.ShortcutFocusReason)
    filter.selectAll()
  }
  function clearFilters() {
    filter.clear()
    store.project = ""
    focusFirst()
  }
  function focusFirst() { list.forceActiveFocus(Qt.ShortcutFocusReason) }
  function pick(index) {
    if (index >= 0 && index < store.rows.length) {
      store.select(index)
      list.positionViewAtIndex(index, ListView.Contain)
    }
  }
  ColumnLayout {
    anchors.fill: parent
    anchors.margins: root.small ? 10 : 16
    spacing: Tokens.space.sm
    TerminalField {
      id: filter
      theme: root.theme
      objectName: "runFilter"
      Layout.fillWidth: true
      placeholderText: root.dense ? "Find a run" : "Find a run or project"
      rightPadding: text ? 36 : 64
      text: root.store.filter
      onTextEdited: root.store.filter = text
      onTextChanged: if (!text && root.store.filter) root.store.filter = ""
      onAccepted: if (root.store.current) root.openRow(root.store.current)
      Keys.onDownPressed: root.focusFirst()
      Keys.onEscapePressed: {
        clear()
        root.focusFirst()
      }
      TerminalText {
        anchors.right: parent.right
        anchors.rightMargin: 8
        anchors.verticalCenter: parent.verticalCenter
        visible: !filter.text
        theme: root.theme
        text: "Ctrl+F"
        muted: true
        small: true
      }
      TerminalButton {
        anchors.right: parent.right
        anchors.rightMargin: 2
        anchors.verticalCenter: parent.verticalCenter
        visible: !!filter.text
        compact: true
        flat: true
        text: "×"
        theme: root.theme
        Accessible.name: "Clear search"
        tooltipText: "Clear search  Esc"
        onClicked: { filter.clear(); root.focusFirst() }
      }
    }
    TerminalButton {
      visible: !!root.store.project && (!root.projectRailVisible || !root.store.projects.includes(root.store.project))
      theme: root.theme
      Layout.fillWidth: true
      text: Rows.project(root.store.project) + "   ×"
      tooltipText: "Clear project filter"
      compact: true
      onClicked: root.store.project = ""
    }
    TerminalText {
      Layout.fillWidth: true
      visible: !!text
      theme: root.theme
      text: root.store.error
      color: root.theme.danger
      wrapMode: Text.Wrap
      small: true
    }
    Rectangle { Layout.fillWidth: true; height: 1; color: root.theme.border; visible: root.dense }
    ListView {
      id: list
      objectName: "inboxList"
      Layout.fillWidth: true
      Layout.fillHeight: true
      clip: true
      activeFocusOnTab: true
      keyNavigationEnabled: false
      boundsBehavior: Flickable.StopAtBounds
      ScrollBar.vertical: ScrollBar {}
      model: root.store.rows
      currentIndex: root.store.index
      Accessible.name: root.dense || root.store.runsOnly ? "Runs" : "Inbox"
      Keys.onUpPressed: root.pick(Math.max(0, currentIndex - 1))
      Keys.onDownPressed: root.pick(Math.min(count - 1, currentIndex + 1))
      Keys.onPressed: function(event) {
        if (event.key === Qt.Key_Home || event.key === Qt.Key_End) {
          root.pick(event.key === Qt.Key_Home ? 0 : count - 1)
          event.accepted = true
        }
      }
      Keys.onReturnPressed: if (root.store.current) root.openRow(root.store.current)
      Keys.onEnterPressed: if (root.store.current) root.openRow(root.store.current)
      Keys.onSpacePressed: root.previewRequested()
      section.property: "group"
      section.delegate: Item {
        required property string section
        width: list.width
        height: root.dense ? 0 : 42
        TerminalText {
          visible: !root.dense
          anchors.verticalCenter: parent.verticalCenter
          theme: root.theme
          text: parent.section + "  [" + (root.store.groups[parent.section] || 0) + "]"
          font.bold: true
          color: parent.section === "Needs me" ? root.theme.accent : root.theme.muted
        }
      }
      delegate: Rectangle {
        id: row
        required property var modelData
        required property int index
        readonly property bool selected: root.dense ? modelData.id === root.runId : ListView.isCurrentItem
        readonly property bool waiting: modelData.group === "Needs me"
        width: list.width
        height: root.small ? 74 : 66
        color: selected ? root.theme.selection : mouse.containsMouse ? root.theme.hover : "transparent"
        Accessible.role: Accessible.ListItem
        Accessible.name: modelData.title + ", " + modelData.reason
        Accessible.selected: selected
        Accessible.onPressAction: root.openRow(modelData)
        Rectangle {
          height: parent.height
          width: 2
          color: root.theme.accent
          visible: row.selected || (row.ListView.isCurrentItem && list.activeFocus)
        }
        Rectangle {
          height: 1
          width: parent.width
          anchors.bottom: parent.bottom
          color: root.theme.border
          visible: !row.selected
        }
        ColumnLayout {
          anchors.fill: parent
          anchors.leftMargin: 12
          anchors.rightMargin: 8
          anchors.topMargin: 8
          anchors.bottomMargin: 8
          spacing: 3
          RowLayout {
            Layout.fillWidth: true
            spacing: 8
            TerminalText {
              theme: root.theme
              Layout.fillWidth: true
              Layout.minimumWidth: 0
              text: row.modelData.title
              font.bold: true
              maximumLineCount: 1
            }
            TerminalText {
              visible: !root.small
              theme: root.theme
              small: true
              Layout.maximumWidth: Math.min(196, list.width * 0.32)
              text: row.modelData.reason
              color: row.waiting ? root.theme.accent : root.theme.muted
            }
            TerminalText {
              text: Rows.ago(row.modelData.time, root.store.clock)
              theme: root.theme
              small: true
              muted: true
              horizontalAlignment: Text.AlignRight
              Layout.preferredWidth: 34
            }
          }
          TerminalText {
            theme: root.theme
            text: [Rows.project(row.modelData.run?.workspace), row.modelData.run?.mode,
              row.modelData.id ? "#" + row.modelData.id.slice(-8) : ""].filter(Boolean).join("  ·  ")
            Layout.fillWidth: true
            small: true
            muted: true
            maximumLineCount: 1
          }
          TerminalText {
            theme: root.theme
            text: row.modelData.reason
            visible: root.small
            Layout.fillWidth: true
            small: true
            color: row.waiting ? root.theme.accent : root.theme.muted
            maximumLineCount: 1
          }
        }
        MouseArea {
          id: mouse
          anchors.fill: parent
          hoverEnabled: true
          onClicked: {
            root.pick(row.index)
            root.focusFirst()
            if (root.dense) root.openRow(row.modelData)
            else if (!root.previewVisible) root.previewRequested()
          }
          onDoubleClicked: if (!root.dense) root.openRow(row.modelData)
        }
      }
      ColumnLayout {
        anchors.centerIn: parent
        width: Math.min(380, parent.width - 16)
        spacing: 12
        visible: !list.count
        TerminalText {
          Layout.fillWidth: true
          theme: root.theme
          horizontalAlignment: Text.AlignHCenter
          font.bold: true
          wrapMode: Text.Wrap
          text: !root.store.connected ? "Daemon offline" : root.store.error ? "Inbox unavailable"
            : root.store.loading ? "Loading runs…" : root.store.filter || root.store.project
              ? "No matching runs" : "No runs yet"
        }
        TerminalText {
          Layout.fillWidth: true
          theme: root.theme
          muted: true
          horizontalAlignment: Text.AlignHCenter
          wrapMode: Text.Wrap
          visible: !root.dense && !root.store.loading
          text: !root.store.connected ? "Start the local Yylva service to load your runs."
            : root.store.filter || root.store.project ? "Clear the filter to see all runs."
            : "Set a workspace and start a run, or open a chat."
        }
        TerminalButton {
          Layout.alignment: Qt.AlignHCenter
          theme: root.theme
          visible: !root.dense && !root.store.loading
          text: root.store.filter || root.store.project ? "Clear filter" : "Open chat"
          onClicked: {
            if (root.store.filter || root.store.project) {
              root.clearFilters()
            } else root.chat()
          }
        }
      }
    }
  }
}
