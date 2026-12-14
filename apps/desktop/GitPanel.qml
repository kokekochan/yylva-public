import QtQuick
import QtQuick.Layouts
import "ThemeTokens.js" as Tokens

Rectangle {
  id: root
  objectName: "gitPanel"
  required property var client
  property string workspace: ""
  property var theme: Tokens.yylvaGreen
  property color accent: theme.accent
  property bool shortcutsEnabled: true
  property string diffMode: "working"
  property var gitStatus: null
  property string statusNotice: ""
  property alias diffFiles: browser.diffFiles
  property alias selectedPath: browser.selectedPath
  property alias filterText: browser.filterText
  property alias treeVisible: browser.treeVisible
  property alias fileCollapsed: browser.fileCollapsed
  property alias collapsedFolders: browser.collapsedFolders
  readonly property alias treeRows: browser.treeRows
  readonly property alias selectedFile: browser.selectedFile
  readonly property alias validSelection: browser.validSelection
  signal closeRequested()

  property bool loaded: false
  property int requestGeneration: 0
  property int writeGeneration: 0
  property bool writing: false
  property var retry: null
  property string pending: ""
  readonly property bool connected: !!client && client.ready !== false
  readonly property int connectionGeneration: client?.connectionGeneration ?? 0
  readonly property bool canWrite: visible && enabled && connected && !!gitStatus && !writing && !pending
  readonly property bool canStage: canWrite && diffMode !== "staged" && validSelection
  readonly property bool canUnstage: canWrite && diffMode !== "working" && validSelection
  readonly property var actions: pending ? confirm.actions
    : [refreshAction, mode, stage, unstage, commit, push, pull, close].concat(browser.actions)

  color: theme.background
  border.color: theme.border
  function activeFile() { return browser.activeFile() }
  function toggleFolder(key) { browser.toggleFolder(key) }
  function focusFirst() { browser.focusFirst() }

  function refresh(initial) {
    if (!loaded) return
    var generation = ++requestGeneration
    var previous = initial ? "" : selectedPath
    pending = ""
    gitStatus = null
    diffFiles = []
    selectedPath = ""
    if (initial) statusNotice = ""
    if (!visible || writing) return
    if (!connected || !workspace) {
      statusNotice = !connected ? "Daemon disconnected" : "Choose a workspace to inspect changes"
      return
    }
    var mode = diffMode
    var target = workspace
    client.gitStatus(target, function(ok, status, snapshot, error) {
      if (generation !== requestGeneration) return
      if (!ok || !snapshot || !snapshot.root || !snapshot.head || !snapshot.index_hash) {
        statusNotice = error || "Git status unavailable"
        return
      }
      client.gitDiff(target, mode, function(ok, status, data, error) {
        if (generation !== requestGeneration) return
        if (!ok || !data || !data.diff || !Array.isArray(data.diff.files)
            || data.mode !== mode || data.root !== snapshot.root
            || data.branch !== snapshot.branch || data.head !== snapshot.head
            || data.diff.tree_hash !== snapshot.index_hash) {
          statusNotice = error || "Git diff unavailable or changed. Press F5 to refresh."
          return
        }
        // Publish the pair together. A vanished path must not select its neighbour.
        diffFiles = data.diff.files
        if (initial && diffFiles.length > 0) selectedPath = diffFiles[0].path
        else if (previous && diffFiles.some(f => f.path === previous)) selectedPath = previous
        gitStatus = snapshot
      })
    })
  }

  function mutate(action) {
    if (!canWrite) return
    var spec = { workspace: gitStatus.root, expected_head: gitStatus.head }
    if (action === "gitStage" || action === "gitUnstage") {
      if (action === "gitStage" ? !canStage : !canUnstage) return
      spec.paths = [selectedPath]
      spec.expected_index_hash = gitStatus.index_hash
    } else if (action === "gitCommit") {
      spec.message = commitInput.text.trim()
      if (!spec.message) return
      spec.expected_index_hash = gitStatus.index_hash
    } else if (action !== "gitPush" && action !== "gitPull") return
    var generation = requestGeneration
    var ticket = ++writeGeneration
    var snapshot = gitStatus
    writing = true
    function send() {
      // The client adds request_id to the spec. Retry only the exact intent.
      var key = JSON.stringify([action, snapshot.branch, spec])
      if (retry && retry.key === key) spec = retry.spec
      else retry = { key: key, spec: spec }
      client[action](spec, function(ok, status, data, error) {
        if (ticket !== writeGeneration) return
        writing = false
        var success = ok && !!data && data.ok !== false && !!data.detail
        if (success) retry = null
        if (generation !== requestGeneration) {
          refresh(true)
          return
        }
        statusNotice = success ? data.detail : (error || "Unexpected Git result. Check status before retrying.")
        if (success && action === "gitCommit") commitInput.text = ""
        refresh(false)
      })
    }
    if (spec.paths) { send(); return }
    // A user may leave the confirmation visible while changing branches elsewhere.
    client.gitStatus(workspace, function(ok, status, latest, error) {
      if (ticket !== writeGeneration) return
      if (generation !== requestGeneration || !ok || !latest || latest.root !== snapshot.root
          || latest.head !== snapshot.head || latest.branch !== snapshot.branch
          || latest.index_hash !== snapshot.index_hash) {
        writing = false
        statusNotice = error || "Git snapshot changed. Inspect it again before continuing."
        refresh(generation !== requestGeneration)
        return
      }
      send()
    })
  }

  function resetConnection() {
    writeGeneration++
    writing = false
    refresh(true)
  }
  onWorkspaceChanged: {
    if (loaded) {
      commitInput.clear()
      filterText = ""
      collapsedFolders = Object.create(null)
      refresh(true)
    }
  }
  onClientChanged: {
    retry = null
    resetConnection()
  }
  onConnectionGenerationChanged: resetConnection()
  onConnectedChanged: if (loaded) Qt.callLater(resetConnection)
  onDiffModeChanged: refresh(true)
  onVisibleChanged: refresh(true)
  Component.onCompleted: {
    loaded = true
    refresh(true)
  }

  component Command: ViewAction {
    listen: root.shortcutsEnabled && root.enabled && root.visible && !root.pending
  }
  Command {
    id: refreshAction
    objectName: "git.refresh"
    text: "Refresh changes"
    shortcut: "F5"
    enabled: !root.writing
    onTriggered: root.refresh(true)
  }
  Command {
    id: mode
    objectName: "git.mode"
    text: "Cycle diff mode"
    shortcut: "Alt+M"
    enabled: !root.writing
    onTriggered: root.diffMode = root.diffMode === "working" ? "staged" : (root.diffMode === "staged" ? "all" : "working")
  }
  Command {
    id: stage
    objectName: "git.stage"
    text: "Stage"
    shortcut: "Ctrl+Alt+S"
    enabled: root.canStage
    onTriggered: root.mutate("gitStage")
  }
  Command {
    id: unstage
    objectName: "git.unstage"
    text: "Unstage"
    shortcut: "Ctrl+Alt+U"
    enabled: root.canUnstage
    onTriggered: root.mutate("gitUnstage")
  }
  Command {
    id: commit
    objectName: "git.commit"
    text: "Commit"
    shortcut: "Ctrl+Alt+C"
    enabled: root.canWrite && commitInput.text.trim().length > 0
    onTriggered: root.pending = "gitCommit"
  }
  Command {
    id: push
    objectName: "git.push"
    text: "Push"
    shortcut: "Ctrl+Alt+P"
    enabled: root.canWrite
    onTriggered: root.pending = "gitPush"
  }
  Command {
    id: pull
    objectName: "git.pull"
    text: "Pull"
    shortcut: "Ctrl+Alt+L"
    enabled: root.canWrite
    onTriggered: root.pending = "gitPull"
  }
  Command {
    id: close
    objectName: "git.close"
    text: "Close changes"
    shortcut: "Alt+Backspace"
    onTriggered: root.closeRequested()
  }

  component Tool: PatchButton {
    theme: root.theme
    accent: root.accent
  }

  ColumnLayout {
    anchors.fill: parent
    anchors.margins: 8
    enabled: !root.pending
    spacing: 8
    GridLayout {
      Layout.fillWidth: true
      columns: root.width < 904 ? 1 : 2
      columnSpacing: 8
      rowSpacing: 4

      RowLayout {
        Layout.fillWidth: true
        spacing: 4
        Text {
          Layout.fillWidth: true
          textFormat: Text.PlainText
          text: "Git  " + (root.gitStatus?.branch || "—")
          elide: Text.ElideRight
          color: root.accent
          font.family: root.theme.fontFamily
          font.bold: true
          font.pixelSize: root.theme.type.body
        }
        Tool {
          command: mode
          text: root.diffMode === "working" ? "Working" : (root.diffMode === "staged" ? "Staged" : "All")
        }
        Tool { command: stage; visible: root.diffMode !== "staged" }
        Tool { command: unstage; visible: root.diffMode !== "working" }
        Tool { command: refreshAction; text: "Refresh" }
      }
      RowLayout {
        Layout.fillWidth: true
        spacing: 4
        TerminalField {
          id: commitInput
          objectName: "gitMessage"
          theme: root.theme
          accent: root.accent
          compact: true
          enabled: !root.writing
          placeholderText: "Commit message"
          Layout.fillWidth: true
          Layout.minimumWidth: 56
          Layout.preferredWidth: 160
          onAccepted: commit.trigger()
        }
        Tool { command: commit }
        Tool { command: push }
        Tool { command: pull }
        Tool { objectName: "closeGit"; command: close; text: "Close" }
      }
    }

    DiffBrowser {
      id: browser
      Layout.fillWidth: true
      Layout.fillHeight: true
      scope: "git"
      theme: root.theme
      accent: root.accent
      shortcutsEnabled: root.shortcutsEnabled
    }

    Text {
      Layout.fillWidth: true
      elide: Text.ElideRight
      visible: !!root.statusNotice || root.writing
      textFormat: Text.PlainText
      text: root.writing ? "Waiting for Git…" : root.statusNotice
      color: root.theme.muted
      font.family: root.theme.fontFamily
      font.pixelSize: root.theme.type.label
    }
  }

  PatchConfirm {
    id: confirm
    visible: !!root.pending
    shortcutsEnabled: root.shortcutsEnabled
    theme: root.theme
    accent: root.accent
    title: root.pending === "gitCommit" ? "Commit staged files"
         : root.pending === "gitPush" ? "Push to origin" : "Pull from upstream"
    message: !root.gitStatus ? "" : root.gitStatus.root + "\n" + root.gitStatus.branch + "  " + root.gitStatus.head
      + "\n\n" + (root.pending === "gitCommit" ? commitInput.text.trim()
        : root.pending === "gitPush" ? "Send this branch to origin and set its upstream."
        : "Fast-forward the current branch and update the checkout.")
    onCancelled: { root.pending = ""; root.focusFirst() }
    onConfirmed: {
      var action = root.pending
      root.pending = ""
      root.mutate(action)
      root.focusFirst()
    }
  }
}
