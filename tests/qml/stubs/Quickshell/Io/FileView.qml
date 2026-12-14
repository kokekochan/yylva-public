import QtQuick

// No disk access. Tests feed synthetic discovery records explicitly.
QtObject {
  property string path
  property bool watchChanges
  property bool printErrors
  property string content
  signal loaded()
  signal loadFailed()
  signal fileChanged()
  function text() { return content }
  function reload() { loaded() }
}
