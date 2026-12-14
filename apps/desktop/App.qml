import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Quickshell
import Quickshell.Io
import qs.Commons
import "ThemeTokens.js" as Tokens

FloatingWindow {
  id: window

  title: "yylva_"
  readonly property var theme: panelLoader.item ? panelLoader.item.tokens : Tokens.yylvaGreen
  color: Qt.alpha(theme.background, panelLoader.item ? panelLoader.item.panelOpacity : 1)
  implicitWidth: 1120
  implicitHeight: 780
  minimumSize: Qt.size(360, 480)
  visible: true
  property bool usageOpen: false
  readonly property url agentsPanelUrl: Qt.resolvedUrl("agents/Panel.qml")

  function closeUsage(chat) {
    usageOpen = false
    if (!panelLoader.item) return
    if (chat) panelLoader.item.showChat()
    else if (panelLoader.item.panelContent) panelLoader.item.panelContent.focusFirst()
  }

  function showWindow() {
    window.visible = true
    if (window.usageOpen) {
      if (usageLoader.failed) reloadUsage.forceActiveFocus()
      else if (usageLoader.ready) usageLoader.item.openFocusItem?.forceActiveFocus()
    } else if (panelLoader.item && panelLoader.item.panelContent) {
      panelLoader.item.panelContent.focusFirst()
    }
  }

  function hideWindow() {
    window.visible = false
  }

  IpcHandler {
    target: "yylva.app"
    function show(): void { window.showWindow() }
    function hide(): void { window.hideWindow() }
    function toggle(): void {
      if (window.visible) window.hideWindow()
      else window.showWindow()
    }
    function usage(): void { window.usageOpen = true; window.showWindow() }
    function command(text: string): string {
      if (!panelLoader.item) return "not-ready"
      panelLoader.item.runSlashCommand(text)
      return "ok"
    }
    function effort(id: string): string {
      if (!panelLoader.item) return "not-ready"
      panelLoader.item.selectEffort(id)
      return panelLoader.item.currentModel ? (panelLoader.item.currentModel.variant || "default") : "none"
    }
    function model(key: string): string {
      if (!panelLoader.item) return "not-ready"
      panelLoader.item.selectModel(key)
      return panelLoader.item.currentModelKey
    }
    function status(): string {
      if (!panelLoader.item) return "not-ready"
      return JSON.stringify({
        ready: panelLoader.item.serviceReady,
        backend: panelLoader.item.backendReady,
        device: panelLoader.item.currentDeviceId,
        model: panelLoader.item.currentModelKey,
        effort: panelLoader.item.currentModel ? panelLoader.item.currentModel.variant : "",
        efforts: panelLoader.item.currentModel ? (panelLoader.item.currentModel.effortVariants || []).length : 0,
        session: panelLoader.item.sessionId,
        error: panelLoader.item.errorText || ""
      })
    }
    function sessions(): string {
      if (!panelLoader.item) return "[]"
      return JSON.stringify(panelLoader.item.allSessions.slice(0, 100).map(function(session) {
        return {
          id: session.id,
          title: session.title || "",
          device: session._deviceId || "local",
          updated: session.time && session.time.updated ? session.time.updated : 0
        }
      }))
    }
    function openSession(id: string): string {
      if (!panelLoader.item) return "not-ready"
      panelLoader.item.openSession(id)
      return "ok"
    }
    function continueLast(): string {
      if (!panelLoader.item) return "not-ready"
      panelLoader.item.continueLast("")
      return "ok"
    }
    function send(text: string): string {
      if (!panelLoader.item) return "not-ready"
      panelLoader.item.sendText(text, false)
      return "ok"
    }
    function orchestrate(goal: string, mode: string, workspace: string): string {
      if (!panelLoader.item) return "not-ready"
      if (workspace) panelLoader.item.workspaceDirectory = workspace
      panelLoader.item.startOrchestratedRun({
        goal: goal,
        mode: mode || "plan",
        roles: panelLoader.item.orchestratorRoles,
        budget: 0,
        concurrency: 2
      })
      return "ok"
    }
    function run(): string {
      if (!panelLoader.item || !panelLoader.item.activeRun) return "null"
      return JSON.stringify(panelLoader.item.activeRun)
    }
    function approveRun(): string {
      if (!panelLoader.item || !panelLoader.item.activeRun) return "not-ready"
      panelLoader.item.approveOrchestratorPlan()
      return "ok"
    }
    function pauseRun(): string {
      if (!panelLoader.item || !panelLoader.item.activeRun) return "not-ready"
      panelLoader.item.pauseOrchestrator()
      return "ok"
    }
    function resumeRun(): string {
      if (!panelLoader.item || !panelLoader.item.activeRun) return "not-ready"
      panelLoader.item.resumeOrchestrator()
      return "ok"
    }
    function cancelRun(): string {
      if (!panelLoader.item || !panelLoader.item.activeRun) return "not-ready"
      panelLoader.item.cancelOrchestrator()
      return "ok"
    }
    function usageData(): string {
      if (!usageLoader.ready) return JSON.stringify({
        status: usageLoader.failed ? Loader.Error : usageLoader.status,
        source: window.agentsPanelUrl,
        error: usageLoader.problem
      })
      var providers = usageLoader.item.providers || []
      var summary = []
      for (var i = 0; i < providers.length; i++) {
        var p = providers[i]
        summary.push({
          providerId: p.providerId || p.id || "",
          name: p.providerName || p.name || "",
          todayPrompts: p.todayPrompts || 0,
          tierLabel: p.tierLabel || "",
          limits: p.limits || []
        })
      }
      return JSON.stringify({ status: usageLoader.status, providers: summary })
    }
  }

  YylvaRim { z: Tokens.elevation.rim; rimColor: window.theme.accent }

  Item {
    id: contentHost
    anchors.fill: parent
    anchors.margins: 2
    visible: window.visible && !window.usageOpen
    enabled: visible
  }

  Rectangle {
    id: usageOverlay
    anchors.fill: parent
    anchors.margins: 2
    z: Tokens.elevation.overlay
    visible: window.usageOpen
    color: window.theme.background
    ColumnLayout {
      anchors.fill: parent
      spacing: 0
      RowLayout {
        Layout.fillWidth: true
        Layout.leftMargin: window.width < 560 ? 8 : 16
        Layout.rightMargin: Layout.leftMargin
        Layout.topMargin: 8
        spacing: 10
        NewChatButton {
          objectName: "usageNewChat"
          theme: window.theme
          compact: usageOverlay.width < 720
          // Releasing this page destroys its editors, including sign-in.
          // Leave them and any outstanding confirmations to their owner.
          readonly property var page: usageLoader.item
          readonly property var view: panelLoader.item?.panelContent
          enabled: !!view && !view.modal && !view.exclusiveActions && !panelLoader.item.paletteOpen
            && !page?.panelContent?.blocked && page?.accounts?.addStage !== "name"
            && page?.accounts?.addStage !== "running"
          onClicked: {
            window.usageOpen = false
            panelLoader.item.resetChat()
          }
        }
        TerminalText {
          text: "Agent usage"
          theme: window.theme
          color: window.theme.accent
          font.bold: true
        }
        TerminalText {
          Layout.fillWidth: true
          Layout.minimumWidth: 0
          theme: window.theme
          text: usageOverlay.width >= 540 && usageLoader.ready && usageLoader.item.indexShown
            ? usageLoader.item.summary.heroPhrase : ""
          small: true
          muted: true
          horizontalAlignment: Text.AlignRight
        }
        TerminalButton {
          text: "‹ Back"
          theme: window.theme
          compact: usageOverlay.width < 720
          onClicked: window.closeUsage(false)
        }
      }
      Item {
        id: usageHost
        Layout.fillWidth: true
        Layout.fillHeight: true
        ColumnLayout {
          id: loading
          objectName: "usageLoading"
          anchors.centerIn: parent
          width: Math.max(0, Math.min(510, parent.width - 32))
          spacing: 12
          visible: usageLoader.active && !usageLoader.ready

          TerminalText {
            Layout.fillWidth: true
            theme: window.theme
            text: usageLoader.failed ? "Usage panel unavailable" : "Loading agent usage…"
            font.bold: true
            color: window.theme.accent
            Accessible.role: usageLoader.failed ? Accessible.AlertMessage : Accessible.StaticText
            Accessible.name: text
          }
          TerminalText {
            objectName: "usageLoadProblem"
            Layout.fillWidth: true
            visible: usageLoader.failed
            theme: window.theme
            text: usageLoader.problem + " To see saved reports, run "
              + (panelLoader.item?.moduleName === "yylva-dev" ? "yylva-dev" : "yylva")
              + " usage list in a terminal. Repair the desktop plugin and restart Yylva."
            wrapMode: Text.Wrap
            elide: Text.ElideNone
          }
          TerminalButton {
            id: reloadUsage
            objectName: "usageRetry"
            visible: usageLoader.failed
            theme: window.theme
            text: "Retry"
            tooltipText: "Reload the Agents panel  [R]"
            primary: true
            onVisibleChanged: if (visible) forceActiveFocus()
            onClicked: usageLoader.reload()
          }
        }
      }
    }

    Loader {
      id: usageLoader
      objectName: "usageLoader"
      active: window.usageOpen
      visible: false
      width: 0
      height: 0

      // Resolve only the embedded plugin. A failed component has diagnostic
      // information, whereas Loader itself exposes only the status enum.
      property var definition: null
      property bool timedOut: false
      readonly property bool compatible: !!item && typeof item.attachContent === "function"
      readonly property bool ready: compatible && !!item.panelContent && item.panelContent.parent === usageHost
      readonly property bool failed: active && !ready && (timedOut || status === Loader.Error
        || definition?.status === Component.Error || (!!item && !compatible))
      readonly property string problem: {
        if (!failed) return ""
        var detail = definition?.errorString() || ""
        if (/ShellIpc|qs\.(Ui|Commons)/.test(detail))
          return "The installed Omarchy shell modules are missing or incompatible."
        if (/No such file|not installed|does not exist/i.test(detail))
          return "The desktop installation is missing a required Agents component."
        return "The desktop and Agents plugin may be different versions."
      }
      sourceComponent: definition?.status === Component.Ready ? definition : null
      function reload() {
        timedOut = false
        definition = null
        if (active) definition = Qt.createComponent(window.agentsPanelUrl)
      }
      onActiveChanged: reload()

      Timer {
        interval: 5000
        running: usageLoader.active && !usageLoader.ready && !usageLoader.failed
        onTriggered: usageLoader.timedOut = true
      }
      onLoaded: {
        if (!compatible) return
        item.embedded = true
        item.allowAdviceDraft = Qt.binding(function() {
          const panel = panelLoader.item
          return !!panel && panel.currentDeviceId === "local" && !panel.busy && !panel.pendingPermission
            && !panel.pendingForms.length && !panel.paletteOpen && !panel.panelContent?.modal
            && !panel.panelContent?.exclusiveActions && !panel.panelContent?.input?.text
            && !panel.attachments.length && !panel.imageAttachments.length
        })
        item.themeMode = Qt.binding(() => panelLoader.item?.themeMode || "yylva-green")
        item.hostTheme = Qt.binding(() => window.theme)
        item.attachContent(usageHost)
      }
    }
    Shortcut { sequence: "R"; enabled: usageLoader.failed; onActivated: usageLoader.reload() }
    Shortcut {
      sequence: "Escape"
      enabled: usageLoader.active && !usageLoader.ready
      onActivated: window.closeUsage(false)
    }

    Connections {
      target: usageLoader.compatible ? usageLoader.item : null
      function onChatRequested() { window.closeUsage(true) }
      function onChooseModelRequested() {
        window.closeUsage(true)
        panelLoader.item?.openPalette("models", "")
      }
      function onDraftAdviceRequested(prompt) {
        const panel = panelLoader.item
        if (!usageLoader.item?.allowAdviceDraft || !prompt || prompt.length > panel.maxInputChars) return
        window.usageOpen = false
        panel.resetChat()
        panel.setWorkspace(panel.paths.home)
        panel.setInputText(prompt)
        panel.statusText = "Usage draft · Check the report and destination before sending."
        panel.focusComposer()
      }
      function onCloseRequested() { window.closeUsage(false) }
    }
  }

  // The same controller and shared AgentView used by the tray widget. The
  // controller stays hidden; only its loaded content is reparented here.
  Loader {
    id: panelLoader
    objectName: "panelLoader"
    source: Qt.resolvedUrl("Panel.qml")
    visible: false
    width: 0
    height: 0
    onLoaded: {
      item.standaloneMode = true
      item.attachContent(contentHost)
      Qt.callLater(item.restoreStandaloneSession)
      window.showWindow()
    }
  }

  Connections {
    target: panelLoader.item
    function onStandaloneShowRequested() { window.showWindow() }
    function onStandaloneHideRequested() { window.hideWindow() }
    function onUsageRequested() { window.usageOpen = true }
  }

  Shortcut { sequence: "Ctrl+Q"; onActivated: Qt.quit() }
  Shortcut { sequence: "Ctrl+W"; onActivated: window.hideWindow() }
}
