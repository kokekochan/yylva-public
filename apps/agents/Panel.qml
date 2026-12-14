import QtQuick
import QtCore
import Quickshell
import Quickshell.Io
import "UsagePaths.js" as Paths
import qs.Commons
import qs.Commons as Commons
import qs.Ui as Ui

// The same account view runs in a bar popup and in the desktop overlay.
// Keep its public entry points here. Lazy visual components receive this
// controller explicitly, including after reparenting to the desktop window.
Ui.Panel {
  id: root
  moduleName: "yylva.agents"
  ipcTarget: "yylva.agents"
  manageIpc: false

  signal closeRequested()
  signal chatRequested()
  signal chooseModelRequested()
  signal draftAdviceRequested(string prompt)
  property bool allowAdviceDraft: false

  property bool embedded: false
  property var anchorItem: null
  property Item contentHost: null
  readonly property Item panelContent: popup.loadedContent
  readonly property Item panelFlick: panelContent ? panelContent.panelFlick : null
  readonly property Item column: panelContent ? panelContent.column : null
  readonly property Item providerSections: panelContent ? panelContent.providerSections : null
  readonly property bool presented: opened || (!!contentHost && contentHost.visible)
  readonly property string executable: Quickshell.env("YYLVA_PROFILE") === "development"
    || moduleName === "yylva-dev.agents" ? "yylva-dev" : "yylva"

  function attachContent(host) {
    contentHost = host
    popup.ensureContent()
    Qt.callLater(attachLoadedContent)
  }

  function attachLoadedContent() {
    var item = popup.loadedContent
    if (!contentHost || !item) return
    if (item.parent !== contentHost) {
      item.parent = contentHost
      item.anchors.fill = contentHost
    }
    if (presented && openFocusItem) openFocusItem.forceActiveFocus()
  }

  function dismiss() {
    if (contentHost) closeRequested()
    else root.close()
  }

  function showChat() {
    if (contentHost) {
      chatRequested()
      return
    }
    root.close()
    if (embedded) chatRequested()
    else Quickshell.execDetached([executable, "gui"])
  }

  function openYylvaTerminal() {
    Quickshell.execDetached([executable, "terminal"])
    if (presented) dismiss()
  }

  function openOpenCode() {
    Util.execArgv(["omarchy-agent", "--agent", "opencode"])
    dismiss()
  }

  function openAgentPicker() {
    Util.execArgv(["omarchy-agent", "--pick"])
    dismiss()
  }

  function editInstructions() {
    Util.execArgv(["omarchy-agent-instructions", "--edit"])
    dismiss()
  }

  // Embedded usage inherits its actual host. The separately installed
  // tray plugin follows the local choice without loading the chat panel.
  property var hostTheme: null
  property string themeMode: userStyle.mode || (settings?.themeMode === "system" ? "system" : "yylva-green")
  readonly property color yylvaGreen: "#5eea8c"
  readonly property bool systemTheme: themeMode === "system"
  readonly property var systemPalette: Commons.Color
  readonly property color accent: hostTheme?.accent || (systemTheme ? systemPalette.accent
    : themeMode === "custom" && userStyle.paint ? userStyle.paint : yylvaGreen)
  readonly property color foreground: hostTheme?.foreground || (systemTheme ? systemPalette.foreground : "#e3ebe5")
  readonly property color surface: hostTheme?.background || (systemTheme ? systemPalette.popups.background : "#111314")
  readonly property color raised: systemTheme ? Qt.tint(surface, alpha(foreground, 0.06)) : "#191b1c"
  readonly property color selection: Qt.tint(surface, alpha(accent, 0.12))
  readonly property color track: systemTheme ? Qt.tint(surface, alpha(foreground, 0.20)) : "#38423e"
  readonly property color dim: systemTheme ? Qt.tint(surface, alpha(foreground, 0.74)) : "#a5b4aa"
  readonly property color urgent: systemTheme ? systemPalette.warning : "#dcffe4"
  FileView {
    id: userStyle
    objectName: "agentThemePreferences"
    property string mode: ""
    property string paint: ""
    readonly property string directory: String(Quickshell.env("YYLVA_STATE_DIR") || "")
    readonly property string base: Quickshell.env("XDG_STATE_HOME")
      || Paths.localPath(StandardPaths.writableLocation(StandardPaths.GenericStateLocation))
    path: (directory.startsWith("/") && directory.length > 1 ? directory : base + "/omarchy/agentchat") + "/state.json"
    watchChanges: !root.hostTheme
    printErrors: false
    onFileChanged: reload()
    onLoadFailed: { mode = ""; paint = "" }
    onLoaded: {
      var data = {}
      try { data = JSON.parse(text()) || {} } catch (e) {}
      paint = /^[a-f0-9]{6}$/i.test(data.resolvedAccent) ? "#" + data.resolvedAccent : ""
      mode = ["system", "custom", "yylva-green"].includes(data.themeMode) ? data.themeMode : ""
    }
  }
  readonly property string fontFamily: "monospace"
  readonly property real labelColumnRatio: 0.30

  function clamp(v, lo, hi) { return Math.max(lo, Math.min(hi, v)) }
  function alpha(c, a) { return Qt.rgba(c.r, c.g, c.b, a) }

  readonly property alias usage: source
  readonly property alias models: owned
  readonly property alias accounts: signin
  readonly property alias actions: actionsController
  readonly property alias nav: navigation
  readonly property alias format: formatter
  readonly property alias summary: totals
  readonly property alias advisor: advice
  readonly property var providers: navigation.dragProviders !== null ? navigation.dragProviders : source.panelProviders

  Main {
    id: source
    settings: root.settings || ({})
    localModelLines: owned.localModelLines
    localDefaultTarget: owned.localDefaultTarget
  }
  AgentActions { id: actionsController; panel: root }
  AccountAccess { id: signin; panel: root }
  AgentModels { id: owned; panel: root }
  UsageFormat { id: formatter; panel: root }
  UsageSummary { id: totals; panel: root }
  UsageAdvisor { id: advice; panel: root }
  AgentNavigation { id: navigation; panel: root }

  function refreshNow() {
    source.refreshAll(true)
    if (picking) signin.probeAccounts()
  }

  // Never alarm for an inactive account, or a model-specific sublimit.
  readonly property bool alarming: providers.some(function(p) {
    if (p.limitsStale || (p.account && p.account.active !== true)) return false
    var limit = formatter.bindingWindow(p)
    return (limit && limit.percent >= 0.9) || formatter.balanceAlarming(p.balance) || formatter.spendAlarming(p.spend)
  })

  readonly property bool anySignedIn: Object.keys(signin.addChecks).some(function(id) {
    return signin.addChecks[id] !== "first"
  })
  readonly property bool hasIndexLocalModel: owned.localModelLines.some(function(line) {
    return source.localModelAdded(line) && line.localModel.target !== owned.settingUpLocal
      && !owned.localSettingUp(owned.localModelState(line.localModel))
  })
  readonly property bool blankSlate: source.enabledProviders.length === 0 && !anySignedIn && !hasIndexLocalModel
  readonly property bool indexShown: signin.addStage === "" && !blankSlate
  readonly property bool picking: signin.addStage === "pick" || (blankSlate && signin.addStage === "")
  readonly property bool addButtonShown: !blankSlate || !picking
  readonly property bool instructionsShown: addButtonShown && signin.addStage === ""
  readonly property string addHeading: signin.setupShown
    ? (signin.addReauth ? Commons.I18n.t("agents.signingInAgain") : Commons.I18n.t("agents.settingUp"))
    : (blankSlate ? Commons.I18n.t("agents.firstBecomesDefault") : Commons.I18n.t("agents.addKinds"))

  onPickingChanged: {
    navigation.resetKeys()
    if (picking && owned.localModelsService) owned.localModelsService.readFreeMemory()
  }

  property bool renaming: false
  property Item pasteFieldItem: null
  readonly property Item openFocusItem: signin.addStage === "running" && signin.addNeedsPaste && pasteFieldItem
    ? pasteFieldItem : panelContent

  function focusKeys() {
    if (panelContent) panelContent.focusKeys()
  }

  property double nowMs: Date.now()
  onPresentedChanged: {
    if (!presented) {
      openRefresh.stop()
      advice.hide()
      navigation.resetProviderDrag()
      actionsController.makesOpenIndex = -1
      return
    }
    actionsController.deleteTarget = null
    if (signin.addStage !== "running") {
      signin.addStage = ""
      signin.addProvider = ""
      signin.addReauth = false
    }
    navigation.resetKeys()
    if (source.enabledProviders.length === 0) signin.probeAccounts()
    nowMs = Date.now()
    if (panelFlick) panelFlick.contentY = 0
    source.reloadDefaults()
    openRefresh.restart()
    if (Object.keys(owned.localModels).some(function(id) { return owned.localModels[id].fits === false }))
      Util.execArgv(["omarchy-models", "status", "--write"])
    Qt.callLater(function() { if (root.presented && root.openFocusItem) root.openFocusItem.forceActiveFocus() })
  }

  Timer {
    id: openRefresh
    interval: Math.max(16, Style.duration(220))
    onTriggered: {
      if (!root.presented) return
      source.refreshLimits()
      if (owned.localModelsService) owned.localModelsService.refreshNetwork()
    }
  }

  Timer {
    interval: 2000
    running: root.presented && !!owned.localModelsService
    repeat: true
    onTriggered: owned.localModelsService.refreshNetwork()
  }

  Timer {
    interval: 30000
    running: root.presented
    repeat: true
    onTriggered: root.nowMs = Date.now()
  }

  Timer {
    interval: 250
    running: root.presented && (owned.localBusy || (signin.cliInstalling && signin.addInstallStage === ""))
    repeat: true
    onTriggered: {
      root.nowMs = Date.now()
      if (signin.cliInstalling && signin.addInstallStage === "")
        signin.addInstallFill = Math.max(signin.addInstallFill,
          formatter.cliInstallProgress("", 0, 0, signin.addInstallStartedMs, root.nowMs))
    }
  }

  Commons.ShellIpc {
    target: root.ipcTarget
    function open(): void { root.open() }
    function close(): void { root.close() }
    function show(): void { root.open() }
    function hide(): void { root.close() }
    function toggle(): void { root.toggle() }
    function refresh(): string { root.refreshNow(); return "ok" }
    // Shown as "true" or "false": omarchy-shell hands every argument over as
    // text, and a bool parameter takes the text "false" as true.
    function showAgent(id: string, shown: string): string { actionsController.setProviderShown(id, shown === "true"); return "ok" }
  }

  function closeForPopoutSwitch() {}

  implicitWidth: button.implicitWidth
  implicitHeight: button.implicitHeight
  Ui.BarIconButton {
    id: button
    objectName: "agentsButton"
    anchors.fill: parent
    bar: root.bar
    visible: !root.embedded && !root.contentHost
    active: true
    activeColor: root.accent
    Accessible.name: tooltipText
    tooltipText: root.alarming ? "Agent usage limit nearly reached" : "Agent usage"
    iconComponent: Component {
      Text {
        text: "%"
        color: root.accent
        font.family: root.fontFamily
        font.pixelSize: button.iconSize
        font.bold: true
        horizontalAlignment: Text.AlignHCenter
        verticalAlignment: Text.AlignVCenter
      }
    }
    onPressed: function(code) {
      if (code === Qt.RightButton) root.openYylvaTerminal()
      else if (code === Qt.MiddleButton) root.refreshNow()
      else root.toggle()
    }
  }

  Ui.KeyboardPanel {
    id: popup
    objectName: "agentsPopup"
    borderSpec: Border.flat(root.accent, Math.max(1, Style.space(2)))
    anchorItem: root.anchorItem || button
    owner: root
    bar: root.bar
    open: root.opened
    yielding: signin.addStage === "" && actionsController.deleteTarget === null && !root.renaming
      && !(root.panelContent && root.panelContent.commandsOpen)
    focusTarget: root.openFocusItem
    contentWidth: popup.fittedContentWidth(Style.space(464))
    contentHeight: popup.fittedContentHeight(popup.loadedContentHeight, Style.space(860))
    content: AgentsBody { panel: root }
    onLoadedContentChanged: root.attachLoadedContent()
  }
}
