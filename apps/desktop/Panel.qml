import QtQuick
import qs.Commons
import qs.Ui
import "Api.js" as Api
import "Leader.js" as Leader
import "ThemeTokens.js" as ThemeTokens
import "shared" as Shared

// Shared panel host. App.qml reparents the same AgentView used by the tray.
// Each controller has an explicit reference to this panel. In particular,
// Api.js stores a per-panel device binding. Importing it in each component
// would create independent bindings and break stale callback rejection.
PanelState {
  id: panelHost

  moduleName: "yylva"
  ipcTarget: "yylva"
  manageIpc: false

  property var anchorItem: null
  property var hostWidget: null
  readonly property var barIdentity: hostWidget || panelHost

  readonly property bool serviceReady: yylvaClient.ready
  property string workspaceDirectory: desktopPaths.home
  readonly property bool daemonRunsAvailable: yylvaClient.ready && yylvaClient.protocol >= 4 && yylvaClient.hasCapability("runs")
  readonly property var api: Api
  readonly property alias client: yylvaClient
  readonly property alias scope: chatScope
  readonly property alias paths: desktopPaths
  readonly property var tokens: ThemeTokens.tokens(themeMode, appearance.systemPalette,
    themeMode === "custom" ? brandColor : null)
  readonly property color contentForeground: tokens.foreground
  readonly property string fontFamily: tokens.fontFamily
  readonly property color brandColor: panelHost.computeBrand(panelHost.accentKey, panelHost.accentShade, panelHost.accentAlpha, panelHost.accentCustom, panelHost.themePalette, panelHost.accentSaturation)
  readonly property color urgentColor: panelHost.brandColor
  readonly property color accentColor: panelHost.brandColor
  readonly property color errorColor: tokens.danger
  readonly property bool creatingRun: runs.creating

  DesktopPaths { id: desktopPaths }
  DesktopIntegrations { id: integrations; paths: desktopPaths; host: panelHost }
  readonly property string stateDir: desktopPaths.stateDir
  readonly property string configDir: desktopPaths.configDir
  readonly property bool tilingEnabled: integrations.tilingEnabled
  readonly property bool quotesEnabled: integrations.quotesEnabled
  function askMao(problem) { integrations.askMao(problem) }
  function newTiledTerminal(onlyTile) { integrations.newTiledTerminal(onlyTile) }

  ChatScope {
    id: chatScope
    workspace: panelHost.workspaceDirectory
    device: panelHost.currentDeviceId
    home: desktopPaths.home
  }
  readonly property string currentAgent: chatScope.agent
  readonly property string newChatHint: panelHost.sessionId === "" ? chatScope.hint : ""

  Shared.YylvaClient {
    id: yylvaClient
    onConnectionChanged: panelHost.handleDaemonConnection()
    onCapabilitiesChanged: if (panelHost.githubRepos.length === 0) panelHost.loadGithubRepos(false)
  }

  ListModel { id: messages }

  Translations { id: strings; directory: Qt.resolvedUrl("i18n") }

  // Exposed to AgentView.qml, which is shared by the tray and standalone app.
  property alias messageModel: messages
  property alias i18n: strings
  readonly property var attachmentDialog: media.imageDialog
  readonly property Item panelContent: panel.loadedContent

  readonly property PanelAppearance appearance: PanelAppearance { root: panelHost }
  readonly property PanelPreferences preferences: PanelPreferences { root: panelHost }
  readonly property PanelConnection connection: PanelConnection { root: panelHost }
  readonly property PanelModels modelsController: PanelModels { root: panelHost }
  readonly property PanelWorkspace workspace: PanelWorkspace { root: panelHost }
  readonly property PanelSessions sessions: PanelSessions { root: panelHost }
  readonly property PanelComposer composer: PanelComposer { root: panelHost }
  readonly property PanelTranscript transcriptView: PanelTranscript { root: panelHost }
  readonly property PanelActivity activity: PanelActivity { root: panelHost }
  readonly property PanelPrompts prompts: PanelPrompts { root: panelHost }
  readonly property PanelMedia media: PanelMedia { root: panelHost }
  readonly property PanelJobs jobs: PanelJobs { root: panelHost }
  readonly property PanelServiceActions serviceActions: PanelServiceActions { root: panelHost }
  readonly property PanelRuns runs: PanelRuns { root: panelHost }
  readonly property PanelCommands paletteActions: PanelCommands { root: panelHost }
  readonly property PanelChatSetup chatSetup: PanelChatSetup { root: panelHost }
  function openChatSetup() { chatSetup.show() }

  function ensureContent() { panel.ensureContent() }

  function open() {
    if (panelHost.standaloneMode) {
      panelHost.standaloneShowRequested()
      return
    }
    if (agentsLoader.item && agentsLoader.item.opened) agentsLoader.item.close()
    panelHost.paletteOpen = false
    panelHost.orchestratorOpen = false
    panelHost.changelogOpen = false
    panelHost.controller.show()
  }

  signal standaloneShowRequested()
  signal standaloneHideRequested()
  signal usageRequested()
  property Item contentHost: null

  function attachContent(host) {
    panelHost.contentHost = host
    panel.ensureContent()
    Qt.callLater(panelHost.attachLoadedContent)
  }

  function attachLoadedContent() {
    if (!panelHost.contentHost || !panel.loadedContent) return
    if (panel.loadedContent.parent !== panelHost.contentHost) {
      panel.loadedContent.parent = panelHost.contentHost
      panel.loadedContent.anchors.fill = panelHost.contentHost
    }
  }

  function showChangelogPanel() {
    if (!panelHost.opened) panelHost.open()
    panelHost.paletteOpen = false
    panelHost.orchestratorOpen = false
    panelHost.changelogOpen = true
    panelHost.markChangelogRead()
  }

  function openExternal(url) {
    var value = String(url || "")
    if (/^(https?:\/\/|mailto:)/i.test(value)) Qt.openUrlExternally(value)
    else panelHost.statusText = "Blocked unsupported link"
  }

  function close() {
    if (panelHost.standaloneMode) {
      panelHost.standaloneHideRequested()
      return
    }
    panelHost.paletteOpen = false
    panelHost.orchestratorOpen = false
    panelHost.changelogOpen = false
    panelHost.controller.hide()
  }

  function toggle() {
    if (panelHost.opened) panelHost.close()
    else panelHost.open()
  }

  function switchPanel(direction) {
    if (panelHost.bar && typeof panelHost.bar.switchPanelFrom === "function")
      return panelHost.bar.switchPanelFrom(panelHost.barIdentity, direction)
    return false
  }

  property bool sidebarOpen: true
  function toggleSidebar() {
    if (managerView === "inbox" && panelContent && panelContent.width >= 1080) sidebarOpen = !sidebarOpen
    else panelHost.openPalette("chats", "")
  }

  function toggleAgents() {
    if (panelHost.standaloneMode) {
      panelHost.usageRequested()
      return
    }
    if (agentsLoader.item && agentsLoader.item.opened) {
      agentsLoader.item.close()
      return
    }
    panelHost.close()
    if (!agentsLoader.item) {
      agentsRequested = true
      agentsLoader.active = true
      return
    }
    agentsLoader.item.open()
  }

  property string managerView: "inbox"
  property string managerRunId: ""
  property string managerReviewId: ""
  property string reviewOrigin: ""

  function switchView(view) {
    paletteOpen = false
    orchestratorOpen = false
    changelogOpen = false
    gitOpen = false
    managerView = view
    if (view === "chat") Qt.callLater(panelHost.focusComposer)
  }

  function focusComposer() {
    if (managerView !== "chat" || paletteOpen || orchestratorOpen || gitOpen || changelogOpen || chatSetup.open
        || pendingPermission || pendingForms.length || !panelContent || !panelContent.input) return
    panelContent.input.forceActiveFocus()
  }

  function showChat() { switchView("chat") }
  function showInbox() { switchView("inbox") }
  function showRun(id) {
    var selected = String(id || managerRunId || (activeRun && activeRun.id) || "")
    if (!selected) return showInbox()
    managerRunId = selected
    managerReviewId = ""
    if (activeRun && activeRun.id !== selected) runs.clearSelected()
    switchView("run")
  }
  function showReview(id, origin) {
    var selected = String(id || managerReviewId || "")
    if (!selected) return showInbox()
    reviewOrigin = origin || ""
    managerReviewId = selected
    switchView("review")
  }

  onBrandColorChanged: if (appearance) appearance.brandApplyTimer.restart()
  onOpenedChanged: {
    if (!opened && chatSetup?.open) chatSetup.hide()
    if (!opened) return
    yylvaClient.reload()
    handleDaemonConnection()
    modelsController.modelFile.reload()
    if (backendReady) {
      refreshDevices()
      connection.pullSyncedPreferences()
    }
    refreshSessions()
    if (!modelsLoaded) refreshModels()
    if (!catalogsLoaded) refreshCatalogs()
    appearance.refreshIcons()
    if (!restoreDone) {
      restoreDone = true
      if (sessionId === "" && lastSession !== "") sessions.openSession(lastSession, true)
    }
    Qt.callLater(panelHost.focusComposer)
  }

  onBarChanged: {
    if (agentsLoader.item) agentsLoader.item.bar = panelHost.bar
  }

  Component.onCompleted: {
    Leader.register(panelHost)
    preferences.ensureStateDir.running = true
    modelsController.modelFile.reload()
    handleDaemonConnection()
    connection.ensureBackend()
    media.readDictationBackend()
  }

  Component.onDestruction: {
    Leader.unregister(panelHost)
    activity.stopEventStream()
    serviceActions.shellMonitor.detach()
    media.clipboardProcess.running = false
  }

  Loader {
    id: agentsLoader
    active: false
    source: Qt.resolvedUrl("agents/Panel.qml")
    width: 0
    height: 0
    onLoaded: {
      item.bar = panelHost.bar
      item.embedded = true
      item.themeMode = Qt.binding(function() { return panelHost.themeMode })
      item.hostTheme = Qt.binding(function() { return panelHost.tokens })
      item.anchorItem = panelHost.anchorItem || button
      if (panelHost.agentsRequested) {
        panelHost.agentsRequested = false
        item.open()
      }
    }
  }

  Connections {
    target: agentsLoader.item
    function onChatRequested() {
      panelHost.open()
      panelHost.showChat()
    }
    function onOpenedChanged() {
      panelHost.agentsOpen = agentsLoader.item ? agentsLoader.item.opened === true : false
    }
  }

  PanelIpc { root: panelHost }

  // These entry points keep AgentView, shell IPC and Commands.js independent
  // of private controller structure. All routes use the same implementations.
  // Theme, color commands and the read-only map from the Rust icon generator.
  function computeBrand(key, shade, alpha, custom, palette, saturation) { return appearance.computeBrand(key, shade, alpha, custom, palette, saturation) }
  function setAccent(spec) { return appearance.setAccent(spec) }
  function setAccentShade(value) { return appearance.setAccentShade(value) }
  function setAccentAlpha(value) { return appearance.setAccentAlpha(value) }
  function setPanelOpacity(value) { return appearance.setPanelOpacity(value) }
  function setAccentSaturation(value) { return appearance.setAccentSaturation(value) }
  function applyPreset(key, shade, saturation, label) { return appearance.applyPreset(key, shade, saturation, label) }
  function setThemeMode(mode) { return appearance.setThemeMode(mode) }
  function resetAccent() { return appearance.resetAccent() }
  function brandHex() { return appearance.brandHex() }
  function themeColorHex() { return appearance.themeColorHex() }
  function modelIcon(model) { return appearance.modelIcon(model) }
  function providerIcon(providerID) { return appearance.providerIcon(providerID) }

  // Window-local input history, saved preferences, snippets and release notes.
  function setInputText(text) { return preferences.setInputText(text) }
  function historyUp() { return preferences.historyUp() }
  function historyDown() { return preferences.historyDown() }
  function loadState() { return preferences.loadState() }
  function restoreStandaloneSession() { return preferences.restoreStandaloneSession() }
  function saveState() { return preferences.saveState() }
  function saveStateNow() { return preferences.saveStateNow() }
  function changelogUnread() { return preferences.changelogUnread() }
  function markChangelogRead() { return preferences.markChangelogRead() }
  function addChangelogEntry(title, changes, files) { return preferences.addChangelogEntry(title, changes, files) }
  function insertSnippet(name) { return preferences.insertSnippet(name) }

  // Daemon lifecycle and device selection. All domains share this panel’s API binding.
  function handleDaemonConnection() { return connection.handleDaemonConnection() }
  function syncNow() { return connection.syncNow() }
  function refreshDevices() { return connection.refreshDevices() }
  function currentDeviceLabel() { return connection.currentDeviceLabel() }
  function useDevice(id) { return connection.useDevice(id) }
  function showDevices() { return connection.showDevices() }
  function addDevice(text) { return connection.addDevice(text) }
  function removeDevice(id) { return connection.removeDevice(id) }
  function configureRemoteHarness(text) { return connection.configureRemoteHarness(text) }

  // Model catalog, selection, variants and provider grouping.
  function modelKey(providerID, modelID) { return modelsController.modelKey(providerID, modelID) }
  function applyChatProfile(profile, refresh) { modelsController.applyChatProfile(profile, refresh) }
  function refreshModels() { return modelsController.refreshModels() }
  function rawModelEfforts(providerID, modelID) { return modelsController.rawModelEfforts(providerID, modelID) }
  function buildModelRows() { return modelsController.buildModelRows() }
  function toggleProviderCollapsed(providerID) { return modelsController.toggleProviderCollapsed(providerID) }
  function setAllProvidersCollapsed(collapsed) { return modelsController.setAllProvidersCollapsed(collapsed) }
  function allProvidersCollapsed() { return modelsController.allProvidersCollapsed() }
  function findModel(key) { return modelsController.findModel(key) }
  function isModelSelected(row) { return modelsController.isModelSelected(row) }
  function isFavorite(row) { return modelsController.isFavorite(row) }
  function toggleFavorite(row) { return modelsController.toggleFavorite(row) }
  function currentModelRef() { return modelsController.currentModelRef() }
  function currentEffortLabel() { return modelsController.currentEffortLabel() }
  function selectEffort(effort) { return modelsController.selectEffort(effort) }
  function selectModel(key) { return modelsController.selectModel(key) }
  function cycleRegion(row) { return modelsController.cycleRegion(row) }
  function cycleModel(delta) { return modelsController.cycleModel(delta) }
  function selectModelByName(name) { return modelsController.selectModelByName(name) }
  function models() { return modelsController.models() }

  // Workspace, agent and skill selectors and repository commands.
  function refreshCatalogs() { return workspace.refreshCatalogs() }
  function setAgent(agentId) { return workspace.setAgent(agentId) }
  function activateSkill(skillId) { return workspace.activateSkill(skillId) }
  function setPreset(name) { return workspace.setPreset(name) }
  function setWorkspace(path) { return workspace.setWorkspace(path) }
  function loadGithubRepos(announce) { return workspace.loadGithubRepos(announce) }
  function openGithubRepo(name) { return workspace.openGithubRepo(name) }
  function publishGithub(message, draft) { return workspace.publishGithub(message, draft) }

  // Session lists, history, tab selection and ownership by device.
  function continueLast(prompt) { return sessions.continueLast(prompt) }
  function refreshSessions() { return sessions.refreshSessions() }
  function toggleAllChats() { return sessions.toggleAllChats() }
  function tabTitle(id) { return sessions.tabTitle(id) }
  function closeTab(id) { return sessions.closeTab(id) }
  function tabWidth(id) { return sessions.tabWidth(id) }
  function setTabWidth(id, width) { return sessions.setTabWidth(id, width) }
  function openSession(id) { return sessions.openSession(id) }
  function nextChat(delta) { return sessions.nextChat(delta) }
  function pinCurrentSession() { return sessions.pinCurrentSession() }
  function renameCurrentSession(title) { return sessions.renameCurrentSession(title) }
  function forkCurrentSession() { return sessions.forkCurrentSession() }
  function deleteCurrentSession() { return sessions.deleteCurrentSession() }
  function archiveCurrentSession(archived) { return sessions.archiveCurrentSession(archived) }

  // Prompt sending, queue, stop, reset, retry and clipboard export.
  function sendFromInput() { return composer.sendFromInput() }
  function sendText(text, fromQueue, queuedFiles) { return composer.sendText(text, fromQueue, queuedFiles) }
  function stopCurrent() { return composer.stopCurrent() }
  function clearInput() { return composer.clearInput() }
  function resetChat() { return composer.resetChat() }
  function retryLast() { return composer.retryLast() }
  function clearQueue() { return composer.clearQueue() }
  function clearView() { return composer.clearView() }
  function compactSession() { return composer.compactSession() }
  function copyLastAnswer() { return composer.copyLastAnswer() }
  function exportChat() { return composer.exportChat() }

  // Redacted, bounded view of the session transcript and tool activity.
  function formatTokens(value) { return transcriptView.formatTokens(value) }
  function cleanText(value) { return transcriptView.cleanText(value) }
  function clip(value) { return transcriptView.clip(value) }
  function openImagePreview(uri) { return transcriptView.openImagePreview(uri) }
  function syncMessages(data) { return transcriptView.syncMessages(data) }
  function transcript() { return transcriptView.transcript() }
  function appendInfo(who, text) { return transcriptView.appendInfo(who, text) }

  // Refresh the selected session via daemon events with a polling fallback.
  function refresh() { return activity.refresh() }
  function setEventLeader(value) { return activity.setEventLeader(value) }

  // Pending session questions, form validation feedback and permission decisions.
  function reviewPermissions() { return prompts.reviewPermissions() }
  function surfaceActions() { return prompts.surfaceActions() }
  function addPendingForm(form) { return prompts.addPendingForm(form) }
  function removePendingForm(id) { return prompts.removePendingForm(id) }
  function refreshForms() { return prompts.refreshForms() }
  function addPendingPermission(request) { return prompts.addPendingPermission(request) }
  function removePendingPermission(id, sid) { return prompts.removePendingPermission(id, sid) }
  function refreshPermission() { return prompts.refreshPermission() }
  function replyPermission(decision) { return prompts.replyPermission(decision) }
  function formFieldVisible(field, answers) { return prompts.formFieldVisible(field, answers) }
  function validateFormAnswer(form, answers) { return prompts.validateFormAnswer(form, answers) }
  function submitFormAnswer(form, answers) { return prompts.submitFormAnswer(form, answers) }
  function cancelForm(form, message) { return prompts.cancelForm(form, message) }

  // File mentions, clipboard and image attachments and voice input.
  function openFilePicker(query) { return media.openFilePicker(query) }
  function searchFilesForPalette(query) { return media.searchFilesForPalette(query) }
  function clearAttachments() { return media.clearAttachments() }
  function currentModelSupportsImages() { return media.currentModelSupportsImages() }
  function attachImage(path) { return media.attachImage(path) }
  function removeImage(index) { return media.removeImage(index) }
  function readClipboardImage() { return media.readClipboardImage() }
  function toggleDictation() { return media.toggleDictation() }
  function installDictationFoss() { return media.installDictationFoss() }
  function readClipboard(mode) { return media.readClipboard(mode) }

  // Background session views, model comparisons, replay and full-text search.
  function replayCurrent() { return jobs.replayCurrent() }
  function findAllChats(query, retried) { return jobs.findAllChats(query, retried) }
  function startBackground(prompt, label, modelRef, compareId, compareRole) { return jobs.startBackground(prompt, label, modelRef, compareId, compareRole) }
  function showJobs() { return jobs.showJobs() }
  function compareModels(prompt) { return jobs.compareModels(prompt) }

  // Commands for the selected service, integrations and version control.
  function showMcp() { return serviceActions.showMcp() }
  function mcpConnect(name) { return serviceActions.mcpConnect(name) }
  function mcpDisconnect(name) { return serviceActions.mcpDisconnect(name) }
  function showIntegrations() { return serviceActions.showIntegrations() }
  function showCredentials() { return serviceActions.showCredentials() }
  function logoutCredential(id) { return serviceActions.logoutCredential(id) }
  function switchCredential(id) { return serviceActions.switchCredential(id) }
  function showPlugins() { return serviceActions.showPlugins() }
  function updatePlugins(targets) { return serviceActions.updatePlugins(targets) }
  function showConfig() { return serviceActions.showConfig() }
  function showService() { return serviceActions.showService() }
  function reloadService() { return serviceActions.reloadService() }
  function showStats() { return serviceActions.showStats() }
  function exportSessionJson() { return serviceActions.exportSessionJson() }
  function importSessionFile(path) { return serviceActions.importSessionFile(path) }
  function showVcs() { return serviceActions.showVcs() }
  function showWorktrees() { return serviceActions.showWorktrees() }
  function createWorktree(name) { return serviceActions.createWorktree(name) }
  function refreshWorktrees() { return serviceActions.refreshWorktrees() }
  function deleteWorktree(directory) { return serviceActions.deleteWorktree(directory) }
  function mcpAdd(name, command) { return serviceActions.mcpAdd(name, command) }
  function mcpRemove(name) { return serviceActions.mcpRemove(name) }
  function authLogin() { return serviceActions.authLogin() }
  function mcpAuth(name) { return serviceActions.mcpAuth(name) }
  function serviceRestart() { return serviceActions.serviceRestart() }
  function servicePair() { return serviceActions.servicePair() }
  function showDiff() { return serviceActions.showDiff() }
  function revertLast() { return serviceActions.revertLast() }
  function clearRevert() { return serviceActions.clearRevert() }
  function runShellCommand(command) { return serviceActions.runShellCommand(command) }
  function stopShell() { return serviceActions.stopShell() }

  // Orchestration form, selected run and revision-bound daemon actions.
  function ensureOrchestratorRoles() { return runs.ensureOrchestratorRoles() }
  function setOrchestratorRole(role, value) { return runs.setOrchestratorRole(role, value) }
  function setOrchestratorWorkers(values) { return runs.setOrchestratorWorkers(values) }
  function useCurrentModelForRoles() { return runs.useCurrentModelForRoles() }
  function openOrchestrator(mode, goal) { return runs.openOrchestrator(mode, goal) }
  function resetOrchestrator() { return runs.resetOrchestrator() }
  function isDaemonRun() { return runs.isDaemonRun() }
  function mapDaemonRun(data) { return runs.mapDaemonRun(data) }
  function syncDaemonRun(data) { return runs.syncDaemonRun(data) }
  function startDaemonRun(spec) { return runs.startDaemonRun(spec) }
  function startOrchestratedRun(spec) { return runs.startOrchestratedRun(spec) }
  function approveOrchestratorPlan() { return runs.approveOrchestratorPlan() }
  function pauseOrchestrator() { return runs.pauseOrchestrator() }
  function resumeOrchestrator() { return runs.resumeOrchestrator() }
  function cancelOrchestrator() { return runs.cancelOrchestrator() }
  function retryOrchestratorTask(taskId) { return runs.retryOrchestratorTask(taskId) }
  function exportOrchestratorRun() { return runs.exportOrchestratorRun() }

  // Command dispatch shared by the palette, slash commands and IPC.
  function runSlashCommand(text) { return paletteActions.runSlashCommand(text) }
  function openPalette(mode, query) { return paletteActions.openPalette(mode, query) }
  function runPaletteItem(item) { return paletteActions.runPaletteItem(item) }
  function paletteItems(query) { return paletteActions.paletteItems(query) }
  function runDetached(args) { return paletteActions.runDetached(args) }
  function runInTerminal(command) { return paletteActions.runInTerminal(command) }
  function openYylvaTerminal() { return paletteActions.openYylvaTerminal() }
  function notify(text) { return paletteActions.notify(text) }
  function toggleNotifications() { return paletteActions.toggleNotifications() }

  YylvaBarButton {
    id: button
    markColor: panelHost.tokens.accent
    anchors.fill: parent
    bar: panelHost.bar
    onPressed: function(buttonCode) {
      if (buttonCode === Qt.RightButton) {
        panelHost.openYylvaTerminal()
      } else if (buttonCode === Qt.MiddleButton) {
        panelHost.resetChat()
      } else {
        panelHost.toggle()
      }
    }
  }

  YylvaPopup {
    id: panel
    rimColor: panelHost.tokens.accent
    anchorItem: panelHost.anchorItem || button
    owner: panelHost
    bar: panelHost.bar
    open: panelHost.opened
    focusTarget: panelHost.managerView === "chat" && panel.loadedContent ? panel.loadedContent.input : panel.loadedContent
    contentWidth: panel.fittedContentWidth(Style.space(960), Style.space(1100))
    contentHeight: panel.fittedContentHeight(Style.space(660), Style.space(800))

    content: AgentView {
      appRoot: panelHost
      keyboardPanel: panel
      gitPanelItem: gitPanel

      GitPanel {
        id: gitPanel
        theme: panelHost.tokens
        accent: panelHost.accentColor
        enabled: !panelHost.chatSetup.open
        shortcutsEnabled: enabled && !panelHost.paletteOpen && !panelHost.orchestratorOpen && !panelHost.agentsOpen
          && !panelHost.changelogOpen && !panelHost.pendingPermission && !panelHost.pendingForms.length
        onVisibleChanged: if (visible) Qt.callLater(gitPanel.focusFirst)
        anchors.fill: parent
        anchors.topMargin: parent.headerHeight
        z: 50
        visible: panelHost.gitOpen
        client: yylvaClient
        workspace: panelHost.workspaceDirectory
        onCloseRequested: panelHost.gitOpen = false
      }
    }
  }

  Connections {
    target: panel
    function onLoadedContentChanged() { panelHost.attachLoadedContent() }
  }
}
