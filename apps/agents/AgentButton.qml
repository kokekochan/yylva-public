import QtQuick
import QtQuick.Controls.Basic as Controls
import qs.Commons
import qs.Ui as Ui
import "AgentCommands.js" as Commands

// Qt handles pointer, touch and accessibility activation. The row cursor
// drives keyboard focus and the same dispatch path as the command list.
Controls.Button {
  id: button
  required property var panel
  required property string kind
  property var subject: 0
  property bool primary: false
  property bool compact: false
  property int alignment: Text.AlignHCenter
  property string description: Commands.label(panel, kind, subject)
  readonly property string shortcut: Commands.shortcuts[kind] || ""
  readonly property bool picked: panel.nav.hasKey(kind, subject)
  readonly property bool hot: hovered || picked || visualFocus

  objectName: "agents." + kind + "." + subject
  Accessible.name: description || text
  Accessible.description: shortcut
  Accessible.focusable: true
  Accessible.focused: picked || activeFocus
  focusPolicy: Qt.NoFocus
  hoverEnabled: true
  horizontalPadding: Style.space(compact ? 6 : 8)
  verticalPadding: Style.space(4)
  font.family: panel.fontFamily
  font.pixelSize: compact ? Style.font.caption : Style.font.bodySmall
  implicitHeight: Math.max(implicitContentHeight + verticalPadding * 2, Style.space(compact ? 24 : 28))
  onHoveredChanged: if (hovered) panel.nav.hoverAt(kind, subject)
  onPickedChanged: if (picked) panel.nav.revealItem(button)
  onClicked: panel.nav.activate({ kind: kind, index: subject })

  background: Rectangle {
    color: button.down || button.hot ? button.panel.selection : button.panel.raised
    border.width: button.picked || button.visualFocus ? 2 : 1
    border.color: button.hot ? button.panel.accent : button.panel.track
  }

  contentItem: Text {
    text: button.text
    font: button.font
    textFormat: Text.PlainText
    color: !button.enabled ? button.panel.dim
      : button.primary || button.hot ? button.panel.accent : button.panel.foreground
    horizontalAlignment: button.alignment
    verticalAlignment: Text.AlignVCenter
    elide: Text.ElideRight
  }

  Ui.PanelToolTip {
    visible: button.hovered && button.description !== ""
    text: button.description + (button.shortcut ? "  [" + button.shortcut + "]" : "")
  }
}
