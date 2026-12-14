import QtQuick
import Quickshell.Io
import "ChatProfile.js" as Profile

// One local CLI call at a time. A profile is safe display data from Rust.
// The credential stays in its masked editor until the helper opens stdin.
QtObject {
  id: setup
  required property var root
  property var profile: null
  property var preview: null
  property var active: null
  property bool open: false
  property bool loaded: false
  property bool dismissed: false
  property string error: ""
  property string notice: ""
  property int revision: 0
  readonly property bool busy: !!active
  readonly property bool writing: active?.op === "save" || active?.op === "clear"
  readonly property bool invite: loaded && !profile && !dismissed && !open
  signal profileReady()
  signal clearEditor()

  Component.onCompleted: Qt.callLater(function() {
    if (!setup.loaded && !setup.busy) setup.reload()
  })

  function skip() {
    dismissed = true
    // Save only the local welcome preference. Never sync the connection.
    root.preferences.stateSaveTimer.restart()
  }

  function show() {
    if (open || root.panelContent?.modal || root.panelContent?.exclusiveActions) return
    if (!root.opened) root.open()
    root.ensureContent()
    root.paletteOpen = false
    open = true
    if (!busy) reload()
  }

  function hide() {
    clearEditor()
    open = false
    invalidate()
    // A submitted write may still finish after a window hides. Keep only
    // that job alive to obtain the authoritative, key-free result.
    if (active && (active.op === "preview" || (writing && !active.submitted))) dispose()
  }

  function invalidate() {
    ++revision
    preview = null
    error = ""
    notice = ""
  }

  function reload() {
    if (busy) return
    clearEditor()
    invalidate()
    loaded = false
    start("show")
  }

  function start(op, selection, keyField) {
    if (busy || !["show", "save", "preview", "clear"].includes(op)) return
    if (op !== "show" && (!open || !loaded)) return
    error = ""
    notice = ""
    if (op === "preview") preview = null
    const input = op === "save" || op === "preview"
    const cli = root.moduleName === "yylva-dev" ? "yylva-dev" : "yylva"
    const job = factory.createObject(setup, {
      op, command: [cli, "chat-profile", op], stdinEnabled: input,
      destination: input ? Profile.destination(op, selection) : null,
      editor: op === "save" && selection.kind !== "managed" ? keyField || null : null,
      captured: revision
    })
    if (!job) {
      error = "Could not start the local chat settings helper."
      return
    }
    active = job
    watchdog.restart()
    job.running = true
  }

  function dispose() {
    const job = active
    active = null
    watchdog.stop()
    if (!job) return
    if (job.editor) job.editor.text = ""
    job.editor = null
    job.running = false
    job.destroy()
  }

  function complete(job) {
    if (job !== active || !job.received || job.exitStatus === null) return
    const op = job.op
    const code = job.exitStatus
    const current = revision === job.captured
    const project = job.destination?.project
    let result = null
    try { result = JSON.parse(job.output) } catch (_) {}
    dispose()
    if (op === "preview" && (!open || !current)) return
    if (code !== 0 || result?.ok !== true || !Profile.validResult(op, result)
        || (op === "preview" && result.preview.project !== project)) {
      if (op === "save") preview = null
      error = Profile.errorHint(result?.error)
      return
    }
    if (op === "preview") {
      preview = result.preview
      return
    }
    profile = result.profile
    loaded = true
    invalidate()
    if (root.applyChatProfile) root.applyChatProfile(profile, op !== "show")
    profileReady()
    if (op !== "show") {
      skip()
      notice = op === "save" ? "Saved for new local chats." : "Connection, key and project approval removed."
    }
  }

  readonly property Timer watchdog: Timer {
    interval: 10000
    onTriggered: {
      setup.dispose()
      setup.loaded = false
      setup.preview = null
      setup.error = "The local helper did not respond. Reload to check your settings."
    }
  }

  readonly property Component factory: Component {
    Process {
      id: job
      required property string op
      required property var destination
      required property var editor
      required property int captured
      property bool submitted: false
      property bool received: false
      property string output: ""
      property var exitStatus: null

      onStarted: {
        if (job !== setup.active || submitted) return
        if (stdinEnabled) {
          if (!setup.open || captured !== setup.revision) {
            setup.dispose()
            return
          }
          // No shell interpolation, arguments, settings or history. Preview
          // always omits the key, even when the editor already contains one.
          const payload = Object.assign({}, destination)
          if (editor && editor.text) payload.api_key = editor.text
          if (editor) editor.text = ""
          editor = null
          write(JSON.stringify(payload) + "\n")
          stdinEnabled = false
        }
        submitted = true
      }
      stderr: StdioCollector { waitForEnd: true }
      stdout: StdioCollector {
        waitForEnd: true
        onStreamFinished: {
          job.output = text
          job.received = true
          setup.complete(job)
        }
      }
      onExited: function(code) {
        job.exitStatus = code
        setup.complete(job)
      }
    }
  }
}
