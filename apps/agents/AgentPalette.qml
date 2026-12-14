import QtQuick
import QtQuick.Controls.Basic as Controls
import qs.Commons

// Freeze labels while typing. Re-resolve the exact account when invoked so a
// background refresh or reorder cannot retarget an action by row number.
Rectangle {
  id: picker
  required property var panel
  property var entries: []
  readonly property var matches: {
    var query = filter.text.trim().toLowerCase()
    return entries.filter(function(command) {
      return (command.label + " " + command.shortcut).toLowerCase().indexOf(query) !== -1
    })
  }
  objectName: "agentCommands"
  visible: false
  color: panel.surface

  function show() {
    entries = panel.nav.commands()
    filter.clear()
    visible = true
    list.currentIndex = matches.length > 0 ? 0 : -1
    filter.forceActiveFocus()
  }

  function dismiss() {
    visible = false
    filter.clear()
    entries = []
    if (panel.presented) panel.focusKeys()
  }

  function invoke(index) {
    var selected = matches[index]
    if (!selected) return
    var fresh = panel.nav.commands().find(function(cmd) {
      return cmd.id === selected.id && cmd.label === selected.label
    })
    if (!fresh) {
      entries = panel.nav.commands()
      return
    }
    dismiss()
    panel.nav.activate(fresh)
  }

  // Catch presses outside the list and prevent them reaching the popup.
  MouseArea { anchors.fill: parent; onClicked: picker.dismiss() }

  Column {
    id: shelf
    anchors.top: parent.top
    anchors.topMargin: Style.space(12)
    anchors.horizontalCenter: parent.horizontalCenter
    width: Math.max(0, Math.min(parent.width - Style.space(16), Style.space(680)))
    spacing: Style.space(8)

    Controls.TextField {
      id: filter
      objectName: "agentCommandFilter"
      width: shelf.width
      height: Style.space(36)
      padding: Style.space(8)
      font.family: picker.panel.fontFamily
      font.pixelSize: Style.font.body
      placeholderText: "Find an action"
      Accessible.name: placeholderText
      Accessible.description: list.currentItem ? list.currentItem.text : ""
      color: picker.panel.foreground
      selectionColor: picker.panel.accent
      selectedTextColor: picker.panel.surface
      placeholderTextColor: picker.panel.dim
      background: Rectangle {
        color: picker.panel.raised
        border.color: picker.panel.accent
      }
      onTextChanged: list.currentIndex = picker.matches.length ? 0 : -1
      Keys.onShortcutOverride: function(event) {
        if (event.key === Qt.Key_Escape || event.key === Qt.Key_Return || event.key === Qt.Key_Enter)
          event.accepted = true
      }
      Keys.onPressed: function(event) {
        if (event.key === Qt.Key_Escape) picker.dismiss()
        else if (event.key === Qt.Key_Up || event.key === Qt.Key_Backtab) list.decrementCurrentIndex()
        else if (event.key === Qt.Key_Down || event.key === Qt.Key_Tab) list.incrementCurrentIndex()
        else if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter) picker.invoke(list.currentIndex)
        else return
        event.accepted = true
      }
    }

    ListView {
      id: list
      objectName: "agentCommandList"
      model: picker.matches
      width: shelf.width
      height: Math.max(0, picker.height - filter.height - shelf.spacing - shelf.anchors.topMargin)
      clip: true
      keyNavigationWraps: true
      delegate: Controls.ItemDelegate {
        id: row
        required property int index
        required property var modelData
        width: list.width
        height: Style.space(32)
        focusPolicy: Qt.NoFocus
        hoverEnabled: true
        text: modelData.label
        Accessible.name: text
        Accessible.description: modelData.shortcut
        background: Rectangle {
          color: row.ListView.isCurrentItem || row.hovered ? picker.panel.selection : picker.panel.raised
          border.color: row.ListView.isCurrentItem ? picker.panel.accent : "transparent"
        }
        contentItem: Item {
          Text {
            anchors.left: parent.left
            anchors.right: shortcut.left
            anchors.rightMargin: Style.space(8)
            anchors.verticalCenter: parent.verticalCenter
            text: row.text
            textFormat: Text.PlainText
            color: row.ListView.isCurrentItem ? picker.panel.accent : picker.panel.foreground
            font.family: picker.panel.fontFamily
            font.pixelSize: Style.font.bodySmall
            elide: Text.ElideRight
          }
          Text {
            id: shortcut
            anchors.right: parent.right
            anchors.verticalCenter: parent.verticalCenter
            text: row.modelData.shortcut
            textFormat: Text.PlainText
            color: picker.panel.dim
            font.family: picker.panel.fontFamily
            font.pixelSize: Style.font.caption
          }
        }
        onClicked: picker.invoke(index)
      }

      Text {
        visible: list.count === 0
        text: "No matching actions"
        color: picker.panel.dim
        font.family: picker.panel.fontFamily
        font.pixelSize: Style.font.bodySmall
      }
    }
  }
}
