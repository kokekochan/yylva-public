import QtQuick
import QtQuick.Layouts

Rectangle {
  id: root
  required property var appRoot
  required property var client
  required property int count
  required property string viewHint
  required property var restoreAction
  readonly property var theme: appRoot.tokens
  readonly property bool restore: restoreAction.enabled
  color: theme.background
  implicitHeight: 32
  Rectangle { width: parent.width; height: 1; color: root.theme.border }
  RowLayout {
    anchors.fill: parent
    anchors.leftMargin: 12
    anchors.rightMargin: 12
    spacing: 8
    Rectangle {
      width: 7
      height: 7
      color: root.client.ready ? root.theme.accent : "transparent"
      border.color: root.theme.accent
    }
    TerminalButton {
      objectName: "deviceSelector"
      theme: root.theme
      flat: true
      compact: true
      Layout.maximumWidth: root.width < 640 ? Math.min(118, Math.max(74, root.width - 266)) : 208
      text: root.appRoot.currentDeviceLabel()
      tooltipText: "Choose device  Ctrl+D"
      onClicked: root.appRoot.openPalette("devices", "")
    }
    TerminalText {
      theme: root.theme
      small: true
      muted: true
      text: root.client.ready ? "Daemon  v" + root.client.protocol : "Offline"
    }
    Item { Layout.fillWidth: true }
    TerminalText {
      visible: root.width >= 840 && !root.restore
      theme: root.theme
      small: true
      muted: true
      text: root.viewHint
    }
    TerminalButton {
      objectName: "restoreDraftButton"
      visible: root.restore
      theme: root.theme
      compact: true
      text: root.restoreAction.text
      tooltipText: "Return to the unsent draft  " + root.restoreAction.shortcut
      onClicked: root.restoreAction.trigger()
    }
    Item { Layout.fillWidth: true }
    TerminalText {
      visible: root.count > 0 && (!root.restore || root.width >= 508)
      theme: root.theme
      small: true
      color: root.theme.accent
      text: root.count + " waiting"
    }
    TerminalButton {
      theme: root.theme
      flat: true
      compact: true
      visible: root.width >= 612
      text: "What's new" + (root.appRoot.changelogUnread() ? " +" : "")
      tooltipText: "Release notes  Ctrl+Shift+L"
      onClicked: root.appRoot.showChangelogPanel()
    }
  }
}
