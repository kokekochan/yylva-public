import QtQuick
import QtQuick.Dialogs
import Quickshell
import Quickshell.Io
import "Security.js" as Security

// File mentions, clipboard and image attachments and voice input.
QtObject {
  id: logic
  required property var root
  readonly property PanelImages images: PanelImages { root: logic.root }
  property var attachmentFile: null
  readonly property bool readingAttachment: attachmentFile !== null
  property var clipboardProcess: clipboardFactory.createObject(logic)
  property bool readingClipboard: false

  // A device's picker results describe that device's filesystem. Invalidate
  // both outstanding callbacks and selectable rows when the context changes.
  readonly property Connections fileScope: Connections {
    target: logic.root
    function onWorkspaceDirectoryChanged() { logic.invalidateFiles() }
    function onCurrentDeviceIdChanged() { logic.invalidateFiles() }
    function onServiceGenerationChanged() { logic.invalidateFiles() }
  }

  function invalidateFiles() {
    root.fileSearchSerial++
    root.lastFileQuery = ""
    root.fileResults = []
    if (root.paletteMode === "files") root.paletteOpen = false
  }

  function searchFiles(query) {
    var value = String(query || "")
    if (value === root.lastFileQuery) return
    root.lastFileQuery = value
    root.fileSearchSerial += 1
    var serial = root.fileSearchSerial
    root.fileResults = []
    if (value.trim() === "") {
      return
    }
    root.api.findFiles(root.workspaceDirectory, value, 50, function(ok, files) {
      if (serial !== root.fileSearchSerial) return
      var entries = ok && Array.isArray(files) ? files : []
      root.fileResults = entries.map(file => typeof file === "string" ? { path: file, type: "file" } : file)
      if (root.panelContent && root.panelContent.palette) root.panelContent.palette.refresh()
    })
  }

  function openFilePicker(query) {
    logic.invalidateFiles()
    if (!root.panelContent || !root.panelContent.input) {
      root.openPalette("files", query || "")
      return
    }
    var input = root.panelContent.input
    var before = input.text.substring(0, input.cursorPosition)
    var match = /@([^\s@]*)$/.exec(before)
    if (match) {
      root.fileMentionStart = input.cursorPosition - match[0].length
      root.fileMentionQuery = match[1]
    } else {
      root.fileMentionStart = input.cursorPosition
      root.fileMentionQuery = ""
    }
    root.openPalette("files", query || "")
  }

  function insertFileMention(path, entryType) {
    if (!root.panelContent || !root.panelContent.input) return
    if (!root.fileResults.some(file => file && file.path === path && file.type === entryType)) return
    if (typeof path !== "string" || !path || /[\u0000\r\n]/.test(path)) return
    var input = root.panelContent.input
    var start = Math.max(0, Math.min(root.fileMentionStart, input.text.length))
    var end = Math.min(input.text.length, start + 1 + root.fileMentionQuery.length)
    if (input.text.substring(start, end) !== "@" + root.fileMentionQuery) end = start
    var mention = "@" + path + " "
    if (input.text.charAt(end) === " ") end++
    input.text = input.text.substring(0, start) + mention + input.text.substring(end)
    input.cursorPosition = start + mention.length
    if (entryType === "file" && root.currentDeviceId === "local") {
      var prefix = root.workspaceDirectory.replace(/\/+$/, "") + "/"
      var local = path.startsWith("/") ? path : prefix + path
      // Out-of-workspace files require a deliberate /attach or file dialog.
      if (local.startsWith(prefix) && !local.split("/").includes("..")) {
        if (logic.mimeForPath(local) !== "") logic.attachImage(local)
        else logic.attachFile(local)
      }
    }
    input.forceActiveFocus()
  }

  function searchFilesForPalette(query) {
    logic.searchFiles(query)
  }

  function attachFile(path) {
    var value = String(path || "").trim()
    if (value === "") {
      root.errorText = "Usage: /attach <absolute path>"
      return
    }
    if (readingAttachment) {
      root.errorText = "Wait for the current attachment to finish loading"
      return
    }
    if (root.attachments.length >= 5) {
      root.errorText = "At most 5 attachments"
      return
    }
    var range = null
    var match = /^(.*):([0-9]+)(?:-([0-9]+))?$/.exec(value)
    if (match) {
      value = match[1]
      range = { start: Math.max(1, Number(match[2])), end: Number(match[3] || match[2]) }
    }
    var file = attachmentFactory.createObject(logic, { range: range })
    if (!file) {
      root.errorText = "Could not read attachment"
      return
    }
    logic.attachmentFile = file
    file.path = value
    if (logic.attachmentFile === file) file.reload()
  }

  function readAttachment(file, loaded) {
    if (logic.attachmentFile !== file) return
    logic.attachmentFile = null
    var path = file.path
    var range = file.range
    var text = ""
    try {
      if (loaded) text = file.text()
    } catch (e) {
      text = ""
    }
    file.destroy()
    if (text === "") {
      root.errorText = "Could not read attachment"
      return
    }
    if (range) {
      var lines = text.split("\n")
      var start = Math.max(1, range.start)
      var end = Math.max(start, range.end)
      text = lines.slice(start - 1, end).join("\n")
    }
    var list = root.attachments.slice()
    if (list.length >= 5) {
      root.errorText = "At most 5 attachments"
      return
    }
    list.push({ path: path, text: Security.redact(text).substring(0, 20000) })
    root.attachments = list
    root.statusText = "Attached " + path
  }

  function resetAttachments() {
    var file = logic.attachmentFile
    logic.attachmentFile = null
    if (file) file.destroy()
    logic.cancelClipboard()
    root.attachments = []
    logic.images.clear()
  }

  function clearAttachments() {
    logic.resetAttachments()
    root.statusText = "Attachments cleared"
  }

  // ---------------------------------------------------------------- media

  function mimeForPath(path) {
    var value = String(path || "").toLowerCase()
    if (value.endsWith(".png")) return "image/png"
    if (value.endsWith(".jpg") || value.endsWith(".jpeg")) return "image/jpeg"
    if (value.endsWith(".webp")) return "image/webp"
    if (value.endsWith(".gif")) return "image/gif"
    if (value.endsWith(".bmp")) return "image/bmp"
    return ""
  }

  function currentModelSupportsImages() {
    if (!root.currentModel) return false
    for (var i = 0; i < root.rawModels.length; i++) {
      var model = root.rawModels[i]
      if (!model || model.providerID !== root.currentModel.providerID) continue
      if (model.id !== root.currentModel.modelID && model.modelID !== root.currentModel.modelID) continue
      var input = model.capabilities && model.capabilities.input
      return input instanceof Array ? input.indexOf("image") >= 0 : true
    }
    return true
  }

  function attachImage(path) {
    var value = String(path || "")
    if (value.indexOf("file://") === 0) {
      try {
        value = value.startsWith("file:///") ? decodeURIComponent(value.substring(7)) : ""
      } catch (e) {
        value = ""
      }
    }
    if (value === "" || /[\u0000\r\n]/.test(value)) {
      root.errorText = "Choose a local file"
      return
    }
    if (!root.opened) root.open()
    root.showChat()
    var mime = logic.mimeForPath(value)
    if (mime === "") {
      logic.attachFile(value)
      return
    }
    logic.images.enqueue(value, mime)
  }

  function removeImage(index) {
    logic.images.remove(index)
  }

  function readClipboardImage() {
    root.showChat()
    logic.images.enqueue("", "")
  }

  // ---------------------------------------------------------------- dictation

  function readDictationBackend() {
    logic.dictationBackendProcess.running = true
  }

  function toggleDictation() {
    if (root.dictationBackend === "") {
      logic.readDictationBackend()
      root.errorText = "Checking dictation backend…"
      return
    }
    if (root.dictationActive) {
      root.dictationActive = false
      logic.dictationStatusTimer.stop()
      Quickshell.execDetached(["omarchy", "dictation", "toggle"])
      logic.dictationReadTimer.restart()
    } else {
      root.dictationStartText = root.panelContent && root.panelContent.input ? root.panelContent.input.text : ""
      Quickshell.execDetached(["omarchy", "dictation", "toggle"])
      root.dictationActive = true
      logic.dictationStatusTimer.start()
      if (root.panelContent && root.panelContent.input) root.panelContent.input.forceActiveFocus()
    }
  }

  function handleDictationStatus(text) {
    var data = null
    try {
      data = JSON.parse(String(text || ""))
    } catch (e) {
      data = null
    }
    if (!data) return
    if (data.phase === "idle_sleep" || data.phase === "idle") {
      root.dictationActive = false
      logic.dictationStatusTimer.stop()
    }
  }

  function readDictation() {
    logic.dictationReadProcess.running = true
  }

  function handleDictationRead(text) {
    var data = null
    try {
      data = JSON.parse(String(text || ""))
    } catch (e) {
      data = null
    }
    var value = ""
    if (typeof data === "string") value = data
    else if (data && typeof data.text === "string") value = data.text
    else if (data && typeof data.transcript === "string") value = data.transcript
    if (value.trim() === "") return
    if (!root.panelContent || !root.panelContent.input) return
    var input = root.panelContent.input
    if (input.text.indexOf(value) >= 0) return
    var cursor = input.cursorPosition
    input.text = input.text.substring(0, cursor) + value + input.text.substring(cursor)
    input.cursorPosition = cursor + value.length
  }

  function installDictationFoss() {
    Quickshell.execDetached(["omarchy-launch-floating-terminal-with-presentation", "omarchy-install-dictation-voxtype"])
  }

  function readClipboard(mode) {
    if (logic.readingClipboard) return
    logic.readingClipboard = true
    root.clipboardMode = mode || "input"
    var cmd = ["wl-paste", "--type", "text", "--no-newline"]
    if (root.clipboardMode === "quick") cmd.push("--primary")
    logic.clipboardProcess.command = cmd
    logic.clipboardTimeout.restart()
    logic.clipboardProcess.running = true
  }

  function cancelClipboard() {
    if (!logic.readingClipboard) return
    logic.clipboardTimeout.stop()
    logic.readingClipboard = false
    var previous = logic.clipboardProcess
    logic.clipboardProcess = clipboardFactory.createObject(logic)
    previous.running = false
    previous.destroy()
  }

  function handleClipboard(text) {
    if (!logic.readingClipboard) return
    logic.cancelClipboard()
    var value = String(text || "")
    if (value.trim() === "") {
      root.errorText = "Clipboard is empty"
      return
    }
    if (root.clipboardMode === "attach") {
      var list = root.attachments.slice()
      if (list.length >= 5) {
        root.errorText = "At most 5 attachments"
        return
      }
      list.push({ path: "clipboard", text: Security.redact(value).substring(0, 20000) })
      root.attachments = list
      root.statusText = "Attached clipboard"
    } else {
      if (!root.opened) root.open()
      root.showChat()
      root.setInputText(value)
      if (root.panelContent && root.panelContent.input) root.panelContent.input.forceActiveFocus()
    }
  }

  readonly property Component attachmentFactory: Component {
    FileView {
      id: file
      required property var range
      printErrors: false
      onLoaded: logic.readAttachment(file, true)
      onLoadFailed: logic.readAttachment(file, false)
    }
  }

  readonly property Timer clipboardTimeout: Timer {
    interval: 6000
    onTriggered: logic.handleClipboard("")
  }

  readonly property Component clipboardFactory: Component {
    Process {
      id: clipboard
      stdout: StdioCollector {
        waitForEnd: true
        onStreamFinished: {
          if (logic.clipboardProcess === clipboard) logic.handleClipboard(text)
        }
      }
      onExited: function(exitCode) {
        if (logic.clipboardProcess === clipboard && exitCode !== 0) logic.handleClipboard("")
      }
    }
  }

  readonly property Process dictationBackendProcess: Process {
    command: ["omarchy-default-dictation"]
    stdout: StdioCollector {
      waitForEnd: true
      onStreamFinished: root.dictationBackend = String(text || "").trim()
    }
  }

  readonly property Process dictationStatusProcess: Process {
    command: ["superwhisper", "status"]
    stdout: StdioCollector {
      waitForEnd: true
      onStreamFinished: logic.handleDictationStatus(text)
    }
  }

  readonly property Process dictationReadProcess: Process {
    command: ["superwhisper", "read"]
    stdout: StdioCollector {
      waitForEnd: true
      onStreamFinished: logic.handleDictationRead(text)
    }
  }

  readonly property FileDialog imageDialog: FileDialog {
    title: "Attach image"
    fileMode: FileDialog.OpenFile
    nameFilters: ["Images (*.png *.jpg *.jpeg *.webp *.gif *.bmp)"]
    onAccepted: logic.attachImage(selectedFile)
  }

  readonly property Timer dictationReadTimer: Timer {
    interval: 900
    onTriggered: logic.readDictation()
  }

  readonly property Timer dictationStatusTimer: Timer {
    interval: 2000
    repeat: true
    onTriggered: logic.dictationStatusProcess.running = true
  }
}
