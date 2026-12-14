import QtQuick
import QtQuick.Layouts
import "RunRows.js" as Rows

// Only use projects already visible in this device's session history. A
// suggestion never opens an old session, scans the disk or clones a repo.
ColumnLayout {
  id: root
  required property var panelRoot
  readonly property var theme: panelRoot.tokens
  readonly property bool home: panelRoot.scope.atHome
  readonly property bool local: panelRoot.currentDeviceId === "local"
  readonly property bool narrow: width < 440
  readonly property var recent: visible && home ? projects() : []

  spacing: theme.space.sm
  visible: panelRoot.messageModel.count === 0 && panelRoot.sessionId === "" && !panelRoot.busy

  function projects() {
    const device = panelRoot.currentDeviceId
    const candidates = []
    for (const session of panelRoot.allSessions) {
      if (!session?.id || session.parentID || session.parent_id || !device
          || session._deviceId !== device || session._deviceOnline === false
          || (session.device_id && session.device_id !== device)
          || (panelRoot.sessionDevices[session.id] && panelRoot.sessionDevices[session.id] !== device)) continue
      const path = session.workspace || session.location?.directory
      if (!Rows.validId(path) || path[0] !== "/" || path.trim() !== path || path.split("/").includes("..")) continue
      const clean = panelRoot.scope.clean(path)
      if (clean === "/" || clean === panelRoot.scope.clean(panelRoot.paths.home)) continue
      candidates.push({ path: clean, time: Number(session.time?.updated || session.updated_at || 0) })
    }
    const paths = []
    for (const candidate of candidates.sort((a,b) => b.time - a.time)) {
      if (!paths.includes(candidate.path)) paths.push(candidate.path)
      if (paths.length === 2) break
    }
    return paths
  }

  function choosePath() {
    // Reuse the workspace command's argument editor and device guard. A
    // draft in the ordinary chat composer must survive this detour.
    const device = panelRoot.currentDeviceId
    panelRoot.openPalette("commands", ">preset.workspace")
    Qt.callLater(function() {
      const picker = root.panelRoot.panelContent?.palette
      if (root.visible && device === root.panelRoot.currentDeviceId
          && root.panelRoot.paletteOpen && picker?.current?.id === "preset.workspace"
          && picker.current.hint && !picker.argumentFor) picker.activate()
    })
  }

  function chooseProject(path) {
    if (!visible || !home || !projects().includes(path)) return
    // The delegate disappears as soon as the workspace changes.
    panelRoot.setWorkspace(path)
    panelRoot.focusComposer()
  }

  component Action: TerminalButton {
    theme: root.theme
    accent: root.panelRoot.accentColor
    compact: root.narrow
  }

  TerminalText {
    objectName: "chatQuestion"
    Layout.fillWidth: true
    theme: root.theme
    color: root.panelRoot.accentColor
    font.bold: true
    font.pixelSize: root.narrow ? theme.type.subtitle : theme.type.title
    text: root.home ? "What repo are we working in today?"
      : !root.local ? "What should we change on " + root.panelRoot.currentDeviceLabel() + "?"
      : "What should we change in " + Rows.project(root.panelRoot.workspaceDirectory) + "?"
    horizontalAlignment: Text.AlignHCenter
    wrapMode: Text.Wrap
    maximumLineCount: 2
  }

  TerminalText {
    Layout.fillWidth: true
    theme: root.theme
    muted: true
    horizontalAlignment: Text.AlignHCenter
    wrapMode: Text.Wrap
    text: !root.home ? "What should stay? How will we test it?"
      : !root.local ? "Choose a project on " + root.panelRoot.currentDeviceLabel() + "."
      : "Pick a repo or ask from Home."
  }

  RowLayout {
    Layout.alignment: Qt.AlignHCenter
    visible: root.recent.length > 0
    spacing: root.theme.space.sm
    Repeater {
      model: root.recent
      delegate: Action {
        required property int index
        required property string modelData
        objectName: "recentProject" + index
        Layout.maximumWidth: Math.max(0, root.width - root.theme.space.sm) / Math.max(1, root.recent.length)
        text: Rows.project(modelData)
        tooltipText: modelData
        Accessible.name: "Use " + modelData
        onClicked: root.chooseProject(modelData)
      }
    }
  }

  RowLayout {
    Layout.alignment: Qt.AlignHCenter
    Layout.topMargin: root.theme.space.xs
    spacing: root.theme.space.xs
    Action {
      objectName: "welcomePlan"
      visible: !root.home && root.local
      text: "Plan together"
      primary: true
      onClicked: root.panelRoot.openOrchestrator("plan", "")
    }
    Action {
      objectName: "welcomeWorkspace"
      text: root.home ? "Choose path" : "Change repo"
      tooltipText: "Set a workspace with /workspace PATH"
      onClicked: root.choosePath()
    }
    Action {
      objectName: "welcomeSetup"
      text: "Set up chat"
      flat: true
      onClicked: root.panelRoot.openChatSetup()
    }
  }
}
