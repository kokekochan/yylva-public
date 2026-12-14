import QtQuick

// Only the displayed command is tracked here. Execution and its timeout
// belong to the daemon. A UI reset detaches without issuing a new command.
QtObject {
  id: root
  required property var api
  required property string device
  required property int generation
  property var active: null
  readonly property int displayLimit: 256 * 1024
  signal outputReady(string command, string output)
  signal stopped()
  signal failed(string message)

  onDeviceChanged: detach()
  onGenerationChanged: detach()

  property Timer timer: Timer {
    interval: 1000
    repeat: true
    onTriggered: root.poll()
  }

  function detach() {
    if (timer) timer.stop()
    root.active = null
  }

  function owns(shell) {
    return shell && shell === root.active && shell.device === root.device && shell.generation === root.generation
  }

  function start(directory, command) {
    if (root.active) {
      root.failed("Wait for the current command to finish or stop it first")
      return
    }
    var shell = {
      id: "", device: root.device, generation: root.generation, directory: directory,
      command: command, cursor: 0, output: "", clipped: false, polling: false, stopping: false
    }
    root.active = shell
    api.runShell(directory, command, function(ok, info, error) {
      if (!root.owns(shell)) return
      if (!ok || !info.id) {
        root.detach()
        root.failed(error || "Missing shell ID")
        return
      }
      shell.id = info.id
      if (shell.stopRequested) root.stop()
      else timer.start()
    })
  }

  function poll() {
    var shell = root.active
    if (!root.owns(shell) || !shell.id || shell.polling || shell.stopping) return
    shell.polling = true
    api.fetchShell(shell.directory, shell.id, function(ok, info, error) {
      if (!root.owns(shell)) return
      if (!ok || shell.stopping) {
        shell.polling = false
        if (!ok && !shell.stopping) root.failed(error)
        return
      }
      if (!info.status || (info.id && info.id !== shell.id)) {
        root.detach()
        root.failed("Unexpected shell status. Check the original device.")
        return
      }
      api.fetchShellOutput(shell.directory, shell.id, shell.cursor, function(outputOk, data, message) {
        if (!root.owns(shell)) return
        shell.polling = false
        if (shell.stopping) return
        if (!outputOk) {
          root.failed(message)
          return
        }
        var previous = shell.cursor
        var next = data.cursor === undefined ? previous : data.cursor
        if (!Number.isSafeInteger(next) || next < previous ||
            (data.output !== undefined && typeof data.output !== "string")) {
          root.detach()
          root.failed("Unexpected shell output. Check the original device.")
          return
        }
        shell.output += data.output || ""
        if (shell.output.length > root.displayLimit) {
          shell.clipped = true
          shell.output = shell.output.slice(-root.displayLimit)
        }
        shell.cursor = next
        // A command can finish before the first output page is displayed.
        // Keep polling a full page while its cursor advances.
        if (info.status === "running" || shell.cursor - previous >= 65536) return
        root.detach()
        root.outputReady(shell.command, (shell.clipped ? "[earlier output omitted]\n" : "") + shell.output)
      })
    })
  }

  function stop() {
    var shell = root.active
    if (!root.owns(shell) || shell.stopping) return
    if (!shell.id) {
      shell.stopRequested = true
      return
    }
    shell.stopping = true
    timer.stop()
    api.killShell(shell.directory, shell.id, function(ok, error) {
      if (!root.owns(shell)) return
      if (!ok) {
        shell.stopping = false
        root.failed(error)
        timer.start()
        return
      }
      root.detach()
      root.stopped()
    })
  }
}
