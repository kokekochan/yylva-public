import QtQuick

TerminalButton {
  required property var command
  compact: true
  text: command.text
  tooltipText: command.text + "  " + command.shortcut
  enabled: command.enabled
  onClicked: command.trigger()
}
