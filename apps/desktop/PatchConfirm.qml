import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import "ThemeTokens.js" as Tokens

// Keep the target and consequence on screen until an explicit second action.
Rectangle {
  id: root
  required property string title
  required property string message
  required property bool shortcutsEnabled
  property var theme: Tokens.yylvaGreen
  property color accent: theme.accent
  signal confirmed()
  signal cancelled()
  readonly property var actions: [accept, cancel]

  anchors.fill: parent
  color: theme.scrim
  z: theme.elevation.dialog
  onVisibleChanged: if (visible) dismiss.forceActiveFocus(Qt.TabFocusReason)

  ViewAction {
    id: accept
    objectName: "patch.confirm"
    text: "Confirm " + root.title.toLowerCase()
    shortcut: "Ctrl+Return"
    enabled: root.visible && root.enabled
    listen: root.shortcutsEnabled
    onTriggered: root.confirmed()
  }
  ViewAction {
    id: cancel
    objectName: "patch.cancel"
    text: "Cancel"
    shortcut: "Esc"
    enabled: root.visible && root.enabled
    listen: root.shortcutsEnabled
    onTriggered: root.cancelled()
  }

  MouseArea { anchors.fill: parent }
  Rectangle {
    anchors.centerIn: parent
    width: Math.min(544, Math.max(0, root.width - 24))
    height: Math.min(root.height, content.implicitHeight + 32)
    color: root.theme.background
    border.color: root.accent
    clip: true
    ColumnLayout {
      id: content
      anchors.fill: parent
      anchors.margins: 16
      spacing: 12
      Text {
        Layout.fillWidth: true
        text: root.title
        textFormat: Text.PlainText
        color: root.accent
        font.family: root.theme.fontFamily
        font.pixelSize: root.theme.type.subtitle
        font.bold: true
      }
      Flickable {
        id: viewport
        Layout.fillWidth: true
        Layout.preferredHeight: Math.min(210, details.implicitHeight)
        clip: true
        contentHeight: details.implicitHeight
        boundsBehavior: Flickable.StopAtBounds
        activeFocusOnTab: contentHeight > height
        Keys.onDownPressed: contentY = Math.max(0, Math.min(contentHeight - height, contentY + 36))
        Keys.onUpPressed: contentY = Math.max(0, contentY - 36)
        onVisibleChanged: contentY = 0
        ScrollBar.vertical: ScrollBar {}
        Text {
          id: details
          objectName: "patchConsequence"
          width: viewport.width - 12
          text: root.message
          textFormat: Text.PlainText
          color: root.theme.foreground
          font.family: root.theme.fontFamily
          font.pixelSize: root.theme.type.body
          wrapMode: Text.Wrap
        }
      }
      RowLayout {
        Layout.fillWidth: true
        spacing: 8
        Item { Layout.fillWidth: true }
        PatchButton {
          id: dismiss
          objectName: "patchCancel"
          theme: root.theme
          accent: root.accent
          command: cancel
        }
        PatchButton {
          objectName: "patchConfirm"
          theme: root.theme
          accent: root.accent
          command: accept
          text: "Confirm"
          primary: true
        }
      }
    }
  }
}
