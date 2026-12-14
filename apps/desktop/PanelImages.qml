import QtQuick
import Quickshell.Io

// A matched Rust helper reads the clipboard or an explicit file and validates
// image bytes. Keep at most three images and 1 MiB combined before base64 so
// the prompt and encoded data fit within the daemon's JSON body limit.
QtObject {
  id: reader
  required property var root
  readonly property int maxBytes: 1024 * 1024
  readonly property int maxImages: 3
  readonly property bool busy: !!active || pending.length > 0
  property var active: null
  property var pending: []

  function usedBytes() {
    return root.imageAttachments.reduce((sum, item) => sum + Number(item.bytes || 0), 0)
  }

  function enqueue(path, mime) {
    var count = root.imageAttachments.length + pending.length + (active ? 1 : 0)
    if (count >= maxImages) {
      root.errorText = "At most three images per prompt"
      return false
    }
    if (reader.usedBytes() >= maxBytes) {
      root.errorText = "Images must fit within 1 MiB combined"
      return false
    }
    root.errorText = ""
    pending = pending.concat([{ path: path || "", mime: mime || "" }])
    reader.next()
    return true
  }

  function next() {
    if (active || !pending.length) return
    var request = pending[0]
    pending = pending.slice(1)
    var cli = root.moduleName === "yylva-dev" ? "yylva-dev" : "yylva"
    var args = request.path ? ["--image-file", request.path] : ["--clipboard-image"]
    var job = factory.createObject(reader, {
      request: request,
      command: [cli, "tui"].concat(args)
    })
    if (!job) {
      root.errorText = "Could not start the image reader"
      Qt.callLater(reader.next)
      return
    }
    active = job
    root.statusText = "Reading image…"
    watchdog.restart()
    job.running = true
  }

  function clear() {
    reader.pending = []
    reader.dispose()
    root.imageAttachments = []
  }

  function remove(index) {
    if (!Number.isInteger(index) || index < 0) return
    var complete = root.imageAttachments.slice()
    if (index < complete.length) {
      complete.splice(index, 1)
      root.imageAttachments = complete
      return
    }
    // Ordering is the displayed attachments, then the active read and
    // finally any waiting requests. Discard output from a removed request.
    index -= complete.length
    if (reader.active && index === 0) {
      reader.dispose()
      reader.next()
      return
    }
    if (reader.active) --index
    reader.pending = reader.pending.filter((item, i) => i !== index)
  }

  function dispose() {
    var job = reader.active
    if (!job) return
    reader.active = null
    watchdog.stop()
    job.running = false
    job.destroy()
    if (root.statusText === "Reading image…") root.statusText = ""
  }

  function imageFromResult(request, text) {
    var result = null
    try { result = JSON.parse(text) } catch (e) { return null }
    var file = result?.file
    if (!file || file.source?.type !== "inline" || !file.name || typeof file.name !== "string"
        || !Number.isSafeInteger(result.bytes) || result.bytes < 1 || result.bytes > maxBytes) return null
    var mime = result.mime
    if (request.path ? mime !== request.mime : !["image/png", "image/jpeg", "image/webp"].includes(mime))
      return null
    var prefix = "data:" + mime + ";base64,"
    if (typeof file.uri !== "string" || !file.uri.startsWith(prefix)
        || file.uri.length !== prefix.length + 4 * Math.ceil(result.bytes / 3)) return null
    return { path: request.path, name: file.name, mime: mime, bytes: result.bytes, dataUrl: file.uri }
  }

  // The process exit signal and the collector can arrive in either order.
  // Never reuse a process across drafts. A late signal from a cancelled
  // request must not populate a different session.
  function complete(job) {
    if (job !== reader.active || job.helperExit === null) return
    if (job.helperExit === 0 && !job.received) return
    var image = job.helperExit === 0 ? reader.imageFromResult(job.request, job.output) : null
    if (!image) {
      root.errorText = job.request.path
        ? "Could not read the image. Choose a regular file up to 1 MiB."
        : "Paste a PNG, JPEG or WebP image up to 1 MiB."
    } else if (reader.usedBytes() + image.bytes > maxBytes) {
      root.errorText = "Images must fit within 1 MiB combined"
    } else {
      root.imageAttachments = root.imageAttachments.concat([image])
      root.statusText = "Attached " + image.name
    }
    reader.dispose()
    Qt.callLater(reader.next)
  }

  readonly property Timer watchdog: Timer {
    interval: 6000
    onTriggered: {
      if (!reader.active) return
      reader.root.errorText = "Image read timed out"
      reader.dispose()
      reader.next()
    }
  }

  readonly property Component factory: Component {
    Process {
      id: job
      required property var request
      property var helperExit: null
      property bool received: false
      property string output: ""
      stdout: StdioCollector {
        waitForEnd: true
        onStreamFinished: {
          if (job !== reader.active) return
          job.output = text
          job.received = true
          reader.complete(job)
        }
      }
      onExited: function(exitCode) {
        job.helperExit = exitCode
        reader.complete(job)
      }
    }
  }

  Component.onDestruction: {
    if (active) active.running = false
  }
}
