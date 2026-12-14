import QtQuick
import Quickshell.Io

// Each subscription owns one process and a fixed device binding. The panel
// decides when to listen or retry, and keeps polling when a stream ends.
QtObject {
  id: root
  required property var client
  required property string device
  required property int generation
  property var active: null
  signal eventLine(string text)
  signal streamEnded()

  onDeviceChanged: close()
  onGenerationChanged: close()

  function close() {
    var stream = root.active
    root.active = null
    if (!stream) return
    stream.running = false
    stream.destroy()
  }

  function open() {
    root.close()
    var types = [
      "session.execution.started", "session.execution.succeeded", "session.execution.failed",
      "session.execution.interrupted", "session.idle", "session.status", "session.text.delta",
      "session.tool.called", "session.tool.success", "session.tool.failed", "permission.asked",
      "permission.replied", "form.created", "form.replied", "form.cancelled",
      "session.usage.updated", "session.created", "session.deleted", "session.renamed",
      "mcp.status.changed", "credential.switched", "integration.updated", "config.updated"
    ]
    var url = root.client.eventStreamUrl(types, root.device)
    if (!url) return false
    // Disable curl config discovery and environment-based routing. The bearer
    // goes to the daemon over stdin and never appears in the argument vector.
    var stream = factory.createObject(root, {
      ownerDevice: root.device,
      ownerGeneration: root.generation,
      command: ["curl", "-q", "--noproxy", "*", "--proto", "=http", "-Nfs", "-K", "-", url]
    })
    if (!stream) return false
    root.active = stream
    stream.running = true
    return true
  }

  property Component factory: Component {
    Process {
      id: stream
      required property string ownerDevice
      required property int ownerGeneration
      readonly property bool ownsConnection: root.active === stream && root.client.ready
        && ownerGeneration === root.generation && ownerDevice === root.device
      stdinEnabled: true
      stdout: SplitParser {
        onRead: function(line) { if (stream.ownsConnection) root.eventLine(line) }
      }
      onStarted: {
        if (ownsConnection) write(root.client.eventCurlConfig())
        stdinEnabled = false
      }
      onExited: function(exitCode) {
        if (root.active !== stream) return
        root.close()
        root.streamEnded()
      }
    }
  }
}
