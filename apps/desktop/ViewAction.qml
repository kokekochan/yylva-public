import QtQuick

// Keep the shortcut visible in the command palette while the palette owns
// the keyboard. Trigger and keyboard paths use the same availability guard.
QtObject {
  id: command
  required property string text
  required property string shortcut
  required property bool listen
  property bool enabled: true
  signal triggered()

  function trigger() {
    if (enabled) triggered()
  }

  readonly property Shortcut binding: Shortcut {
    sequence: command.shortcut
    enabled: command.listen && command.enabled
    autoRepeat: false
    onActivated: command.trigger()
  }
}
