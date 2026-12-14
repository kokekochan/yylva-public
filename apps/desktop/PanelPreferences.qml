import QtQuick
import Quickshell
import Quickshell.Io
import "Security.js" as Security
import "Changelog.js" as Changelog

// Window-local input history, saved preferences, snippets and release notes.
QtObject {
  id: logic
  required property var root

  function isSensitiveHistory(text) {
    return Security.sensitiveCommand(text)
  }

  function loadHistory() {
    var data = null
    try {
      data = JSON.parse(logic.historyFile.text())
    } catch (e) {
      data = null
    }
    var list = data instanceof Array ? data : []
    var clean = []
    for (var i = 0; i < list.length; i++) {
      if (typeof list[i] !== "string" || list[i].trim() === "") continue
      if (logic.isSensitiveHistory(list[i])) continue
      if (clean.indexOf(list[i]) < 0) clean.push(list[i])
    }
    root.promptHistory = clean.slice(-200)
  }

  function saveHistory() {
    var merged = []
    var seen = {}
    var disk = []
    try {
      var parsed = JSON.parse(logic.historyFile.text())
      if (parsed instanceof Array) disk = parsed
    } catch (e) {}
    var sources = [disk, root.promptHistory]
    for (var s = 0; s < sources.length; s++) {
      for (var i = 0; i < sources[s].length; i++) {
        var value = sources[s][i]
        if (typeof value !== "string" || value.trim() === "") continue
        if (logic.isSensitiveHistory(value) || seen[value]) continue
        seen[value] = true
        merged.push(value)
      }
    }
    root.promptHistory = merged.slice(-200)
    logic.historyFile.setText(JSON.stringify(root.promptHistory))
    Quickshell.execDetached(["chmod", "600", root.stateDir + "/history.json"])
  }

  function pushHistory(text) {
    var value = String(text || "")
    if (value.trim() === "" || logic.isSensitiveHistory(value)) return
    var last = root.promptHistory.length > 0 ? root.promptHistory[root.promptHistory.length - 1] : ""
    if (last !== value) {
      var next = root.promptHistory.slice()
      next.push(value)
      root.promptHistory = next.slice(-200)
      logic.saveHistory()
    }
    root.historyIndex = -1
    root.historyDraft = ""
  }

  function setInputText(text) {
    if (root.panelContent && root.panelContent.input) {
      var input = root.panelContent.input
      input.text = text
      input.cursorPosition = input.text.length
      return
    }
    root.ensureContent()
    Qt.callLater(function() {
      if (root.panelContent && root.panelContent.input) {
        var input = root.panelContent.input
        input.text = text
        input.cursorPosition = input.text.length
      }
    })
  }

  function historyUp() {
    if (root.promptHistory.length === 0) return
    if (root.historyIndex === -1) {
      var draft = root.panelContent && root.panelContent.input ? root.panelContent.input.text : ""
      root.historyDraft = logic.isSensitiveHistory(draft) ? "" : draft
      root.historyIndex = root.promptHistory.length - 1
    } else if (root.historyIndex > 0) {
      root.historyIndex -= 1
    }
    logic.setInputText(root.promptHistory[root.historyIndex])
  }

  function historyDown() {
    if (root.historyIndex === -1) return
    if (root.historyIndex < root.promptHistory.length - 1) {
      root.historyIndex += 1
      logic.setInputText(root.promptHistory[root.historyIndex])
    } else {
      root.historyIndex = -1
      logic.setInputText(root.historyDraft)
    }
  }

  // ---------------------------------------------------------------- state

  function rememberSession(id) {
    root.lastSession = id
    var next = Object.assign({}, root.deviceSessions)
    next[root.currentDeviceId] = id
    root.deviceSessions = next
  }

  function loadState() {
    var data = null
    try {
      data = JSON.parse(logic.stateFile.text())
    } catch (e) {
      data = null
    }
    if (!data) return
    if (data.pinnedSessions instanceof Array) root.pinnedSessions = data.pinnedSessions.map(String)
    if (data.sessionModels && typeof data.sessionModels === "object") root.sessionModels = data.sessionModels
    if (Array.isArray(data.favoriteModels)) {
      var favorites = data.favoriteModels.filter(item => item && typeof item.providerID === "string"
        && typeof item.modelID === "string")
      if (JSON.stringify(root.favoriteModels) !== JSON.stringify(favorites)) {
        root.favoriteModels = favorites
        root.modelsController.loadModels()
      }
    }
    if (data.collapsedProviders && typeof data.collapsedProviders === "object") root.collapsedProviders = data.collapsedProviders
    if (data.deviceSessions && typeof data.deviceSessions === "object") root.deviceSessions = data.deviceSessions
    if (data.sessionDevices && typeof data.sessionDevices === "object") root.sessionDevices = data.sessionDevices
    if (typeof data.lastChangelogSeen === "string") root.lastChangelogSeen = data.lastChangelogSeen
    if (data.chatSetupDismissed === true) root.chatSetup.dismissed = true
    if (typeof data.notificationsEnabled === "boolean") root.notificationsEnabled = data.notificationsEnabled
    if (typeof data.sidebarVisible === "boolean") root.sidebarVisible = data.sidebarVisible
    if (data.openTabs instanceof Array) root.openTabs = data.openTabs.map(String)
    if (data.tabWidths && typeof data.tabWidths === "object") root.tabWidths = data.tabWidths
    // Restore once. Another panel updating its own preferences must never
    // redirect a live conversation or a pending approval in this window.
    if (!root.stateLoaded) {
      if (typeof data.currentDeviceId === "string" && data.currentDeviceId) root.connection.selectDevice(data.currentDeviceId)
      var saved = root.deviceSessions[root.currentDeviceId]
      if (typeof saved !== "string") saved = data.lastSession
      if (typeof saved === "string" && (root.sessionDevices[saved] || "local") === root.currentDeviceId)
        logic.rememberSession(saved)
    }
    if (typeof data.lastSyncAt === "number") root.lastSyncAt = data.lastSyncAt
    if (typeof data.currentPreset === "string") root.currentPreset = data.currentPreset
    if (typeof data.workspaceDirectory === "string") root.workspaceDirectory = data.workspaceDirectory
    if (typeof data.showAllChats === "boolean") root.showAllChats = data.showAllChats
    if (data.orchestratorRoles && typeof data.orchestratorRoles === "object") root.orchestratorRoles = data.orchestratorRoles
    if (typeof data.orchestratorConcurrency === "number") root.orchestratorConcurrency = data.orchestratorConcurrency
    if (typeof data.orchestratorBudget === "number") root.orchestratorBudget = data.orchestratorBudget
    if (typeof data.orchestratorMode === "string") root.orchestratorMode = data.orchestratorMode
    root.appearance.applyThemePrefs(data)
    root.stateLoaded = true
    Qt.callLater(logic.restoreStandaloneSession)
  }

  function restoreStandaloneSession() {
    if (!root.standaloneMode || root.restoreDone || !root.stateLoaded || !root.serviceReady) return
    root.restoreDone = true
    if (root.sessionId === "" && root.lastSession !== "") root.sessions.openSession(root.lastSession, true)
  }

  function saveState() {
    logic.stateSaveTimer.restart()
    logic.syncPreferencesTimer.restart()
  }

  function saveStateNow() {
    var disk = {}
    try {
      var parsed = JSON.parse(logic.stateFile.text())
      if (parsed && typeof parsed === "object") disk = parsed
    } catch (e) {}
    var modelMap = {}
    var diskModels = disk.sessionModels && typeof disk.sessionModels === "object" ? disk.sessionModels : {}
    for (var dm in diskModels) modelMap[dm] = diskModels[dm]
    var keys = Object.keys(root.sessionModels)
    for (var i = Math.max(0, keys.length - 200); i < keys.length; i++) modelMap[keys[i]] = root.sessionModels[keys[i]]
    var recentByDevice = Object.assign({}, disk.deviceSessions || {})
    recentByDevice[root.currentDeviceId] = root.lastSession
    var deviceMap = {}
    var diskDevices = disk.sessionDevices && typeof disk.sessionDevices === "object" ? disk.sessionDevices : {}
    for (var dd in diskDevices) deviceMap[dd] = diskDevices[dd]
    for (var d in root.sessionDevices) deviceMap[d] = root.sessionDevices[d]
    // The watched file supplies the initial lists and peer updates. Merging
    // them with their former contents would resurrect removals. Favorite
    // entries must retain their provider/model IDs across a restart.
    logic.stateFile.setText(JSON.stringify({
      pinnedSessions: root.pinnedSessions.slice(0, 200),
      sessionModels: modelMap,
      favoriteModels: root.favoriteModels.slice(0, 100),
      collapsedProviders: root.collapsedProviders,
      lastSession: root.lastSession,
      deviceSessions: recentByDevice,
      sessionDevices: deviceMap,
      lastChangelogSeen: root.lastChangelogSeen,
      chatSetupDismissed: root.chatSetup.dismissed || disk.chatSetupDismissed === true,
      notificationsEnabled: root.notificationsEnabled,
      sidebarVisible: root.sidebarVisible,
      openTabs: root.openTabs.slice(0, 40),
      tabWidths: root.tabWidths,
      currentDeviceId: root.currentDeviceId,
      lastSyncAt: root.lastSyncAt,
      currentPreset: root.currentPreset,
      workspaceDirectory: root.workspaceDirectory,
      showAllChats: root.showAllChats,
      themeMode: root.themeMode,
      resolvedAccent: root.brandHex(),
      accentKey: root.accentKey,
      accentShade: root.accentShade,
      accentSaturation: root.accentSaturation,
      accentAlpha: root.accentAlpha,
      accentCustom: root.accentCustom,
      panelOpacity: root.panelOpacity,
      orchestratorRoles: root.orchestratorRoles,
      orchestratorConcurrency: root.orchestratorConcurrency,
      orchestratorBudget: root.orchestratorBudget,
      orchestratorMode: root.orchestratorMode
    }))
  }

  function loadChangelog() {
    root.changelogEntries = Changelog.parse(logic.changelogFile.text())
  }

  function changelogUnread() {
    if (root.changelogEntries.length === 0) return false
    return String(root.changelogEntries[0].id || "") !== root.lastChangelogSeen
  }

  function markChangelogRead() {
    if (root.changelogEntries.length === 0) return
    root.lastChangelogSeen = String(root.changelogEntries[0].id || "")
    logic.saveState()
  }

  function addChangelogEntry(title, changes, files) {
    var next = Changelog.add(root.changelogEntries, title, changes, files)
    root.changelogEntries = next
    logic.changelogFile.setText(Changelog.serialize(next))
    return "ok"
  }

  function loadSnippets() {
    var data = null
    try {
      data = JSON.parse(logic.snippetsFile.text())
    } catch (e) {
      data = null
    }
    var list = []
    if (data instanceof Array) {
      for (var i = 0; i < data.length; i++) {
        if (data[i] && typeof data[i].name === "string")
          list.push({ name: data[i].name, text: String(data[i].text || "") })
      }
    } else if (data && typeof data === "object") {
      var keys = Object.keys(data)
      for (var k = 0; k < keys.length; k++) list.push({ name: keys[k], text: String(data[keys[k]] || "") })
    }
    root.snippets = list
  }

  function insertSnippet(name) {
    var query = String(name || "").trim().toLowerCase()
    if (query === "") {
      root.errorText = "Usage: /snippet <name>"
      return
    }
    for (var i = 0; i < root.snippets.length; i++) {
      if (root.snippets[i].name.toLowerCase() === query) {
        if (!root.opened) root.open()
        logic.setInputText(root.snippets[i].text)
        if (root.panelContent && root.panelContent.input) root.panelContent.input.forceActiveFocus()
        return
      }
    }
    root.errorText = "No snippet named " + name
  }

  readonly property Process ensureStateDir: Process {
    command: ["mkdir", "-p", root.stateDir, root.configDir]
    running: false
    onExited: function(exitCode) {
      logic.historyFile.reload()
      logic.stateFile.reload()
      logic.snippetsFile.reload()
      logic.changelogFile.reload()
    }
  }

  readonly property FileView historyFile: FileView {
    path: root.stateDir + "/history.json"
    atomicWrites: true
    watchChanges: true
    printErrors: false
    onLoaded: logic.loadHistory()
    onLoadFailed: root.promptHistory = []
    onFileChanged: reload()
  }

  readonly property FileView stateFile: FileView {
    path: root.stateDir + "/state.json"
    atomicWrites: true
    watchChanges: true
    printErrors: false
    onLoaded: logic.loadState()
    onLoadFailed: root.lastSession = ""
    onFileChanged: reload()
  }

  readonly property FileView changelogFile: FileView {
    path: root.stateDir + "/changelog.json"
    atomicWrites: true
    watchChanges: true
    printErrors: false
    onLoaded: logic.loadChangelog()
    onLoadFailed: root.changelogEntries = []
    onFileChanged: reload()
  }

  readonly property FileView snippetsFile: FileView {
    path: root.configDir + "/snippets.json"
    printErrors: false
    onLoaded: logic.loadSnippets()
    onLoadFailed: root.snippets = []
  }

  readonly property Timer syncPreferencesTimer: Timer {
    interval: 800
    onTriggered: root.connection.syncPreferences()
  }

  readonly property Timer stateSaveTimer: Timer {
    interval: 300
    onTriggered: logic.saveStateNow()
  }
}
