import QtQuick

// Simulate data, late exits and writes without launching a process.
QtObject {
  property bool stdinEnabled
  property bool running
  property var command
  property var stdout
  property string written
  signal started()
  signal exited(int exitCode)
  function write(text) { written += text }
}
