import QtQuick
import QtQuick.Controls.Basic as Controls
import qs.Commons
import qs.Commons as Commons

// An inline editor consumes submission and cancellation before the panel's
// row navigation can see them. Never pass a pasted key through the palette.
Controls.TextField {
  id: field
  required property var panel
  signal submitted(string value)
  signal canceled()

  font.family: panel.fontFamily
  font.pixelSize: Style.font.bodySmall
  color: panel.foreground
  placeholderTextColor: panel.dim
  selectionColor: panel.accent
  selectedTextColor: panel.surface
  implicitHeight: Math.max(contentHeight + Style.space(12), Style.space(32))
  leftPadding: Style.space(8)
  rightPadding: confirm.width + Style.space(8)
  background: Rectangle {
    color: field.panel.raised
    border.color: field.activeFocus ? field.panel.accent : field.panel.track
  }

  function submit() {
    var value = text.trim()
    if (value !== "") submitted(value)
  }

  Keys.onShortcutOverride: function(event) {
    if ([Qt.Key_Return, Qt.Key_Enter, Qt.Key_Escape].indexOf(event.key) >= 0) event.accepted = true
  }
  Keys.onReturnPressed: function(event) { submit(); event.accepted = true }
  Keys.onEnterPressed: function(event) { submit(); event.accepted = true }
  Keys.onEscapePressed: function(event) { canceled(); event.accepted = true }

  Controls.Button {
    id: confirm
    focusPolicy: Qt.NoFocus
    hoverEnabled: true
    enabled: field.text.trim() !== ""
    Accessible.name: Commons.I18n.t("common.confirm")
    anchors.right: parent.right
    anchors.margins: Style.space(4)
    anchors.verticalCenter: parent.verticalCenter
    width: Style.space(32)
    height: parent.height - Style.space(8)
    background: Rectangle { color: confirm.hovered ? field.panel.selection : "transparent" }
    contentItem: Text {
      text: "OK"
      font: field.font
      color: confirm.enabled ? field.panel.accent : field.panel.dim
      horizontalAlignment: Text.AlignHCenter
      verticalAlignment: Text.AlignVCenter
    }
    onClicked: field.submit()
  }
}
