import QtQuick

// Daemon lifecycle and device selection. All domains share this panel’s API binding.
QtObject {
  id: logic
  required property var root

  function resetConnectionState() {
    root.api.invalidateRequests()
    root.requestSerial += 1
    root.serviceGeneration += 1
    root.activity.stopEventStream()
    logic.serviceRetryTimer.stop()
    root.jobs.jobTimer.stop()
    root.promptQueue = []
    root.formBusy = false
    root.pendingDeleteId = ""
    root.runs.disconnected()
    root.modelsLoaded = false
    root.catalogsLoaded = false
    root.agentsLoaded = false
    root.commandsLoaded = false
    root.skillsLoaded = false
    root.agentList = []
    root.openCodeCommands = []
    root.skillList = []
    root.rawModels = []
    root.providerNames = {}
    root.refreshInFlight = false
    root.refreshQueued = false
    root.activity.pollTimer.stop()
    root.activity.eventWatchdog.stop()
    root.activity.eventRefreshTimer.stop()
    root.activity.eventRestartTimer.stop()
    root.busy = false
    if (root.sessionId !== "") {
      root.composer.parkDraft()
      root.media.resetAttachments()
    }
    root.sessionId = ""
    root.pendingUser = ""
    root.pendingImages = []
    root.statusText = ""
    root.activityText = ""
    root.usageText = ""
    root.errorText = ""
    root.pendingForms = []
    root.pendingPermissions = []
    root.pendingPermission = null
    root.pollFailures = 0
    root.pollTicks = 0
    root.openCodeReady = false
    root.lastUserMessageId = ""
    root.messageSignature = ""
    root.messageModel.clear()
  }

  function handleDaemonConnection() {
    root.api.setClient(root.client.ready ? root.client : null)
    root.api.setDevice(root.currentDeviceId)
    root.backendReady = root.client.ready
    if (!root.client.ready) {
      root.backendError = root.client.lastError
      if (root.daemonConnected) logic.resetConnectionState()
      root.daemonConnected = false
      return
    }
    if (root.daemonConnected) return
    root.daemonConnected = true
    root.backendError = ""
    root.backendLaunchAttempted = false
    logic.refreshBackend()
    logic.refreshSelectedService()
  }

  function refreshBackend() {
    if (!root.client.ready) {
      root.backendReady = false
      logic.ensureBackend()
      return
    }
    root.client.get("/v1/health", function(ok, status, data, error) {
      root.backendReady = ok
      if (!ok) {
        root.backendError = error || "yylva daemon unavailable"
        root.backendLaunchAttempted = false
        return
      }
      root.backendError = ""
      if (root.backendDevices.length === 0) logic.refreshDevices()
      logic.pullSyncedPreferences()
      if (!root.openCodeReady && !logic.serviceRetryTimer.running) logic.refreshSelectedService()
    })
  }

  function ensureBackend() {
    if (root.client.ready) {
      logic.handleDaemonConnection()
      return
    }
    if (root.backendLaunchAttempted) return
    root.backendLaunchAttempted = true
    root.client.ensureService()
    logic.backendBootTimer.restart()
  }

  function refreshSelectedService() {
    if (!root.client.ready) return
    root.api.fetchServerInfo(function(ok, data, error) {
      root.serviceStartAttempts += 1
      if (!ok) {
        root.backendError = error || "Selected service unavailable"
        root.openCodeReady = false
        logic.serviceRetryTimer.restart()
        return
      }
      var wasReady = root.openCodeReady
      root.openCodeReady = true
      root.backendError = ""
      logic.serviceRetryTimer.stop()
      if (!wasReady || !root.modelsLoaded || !root.catalogsLoaded) {
        root.refreshSessions()
        root.refreshModels()
        root.refreshCatalogs()
      }
      if (!root.eventConnected) root.activity.restartEventStream()
      if (root.backgroundJobs.length) root.jobs.jobTimer.start()
      root.restoreStandaloneSession()
    })
  }

  function syncPreferences(done) {
    if (!root.backendReady) {
      if (done) done()
      return
    }
    var now = Date.now()
    root.lastSyncAt = now
    root.api.syncPreferences({
      notificationsEnabled: root.notificationsEnabled,
      currentPreset: root.currentPreset,
      workspaceDirectory: root.workspaceDirectory,
      showAllChats: root.showAllChats,
      openTabs: root.openTabs,
      tabWidths: root.tabWidths,
      sidebarVisible: root.sidebarVisible,
      themeMode: root.themeMode,
      accentKey: root.accentKey,
      accentShade: root.accentShade,
      accentSaturation: root.accentSaturation,
      accentAlpha: root.accentAlpha,
      accentCustom: root.accentCustom,
      panelOpacity: root.panelOpacity
    }, now, done)
  }

  function syncNow() {
    if (!root.backendReady) {
      root.errorText = "Backend is not ready"
      return
    }
    logic.syncPreferences(function() { logic.pullSyncedPreferences() })
    logic.refreshDevices()
    root.statusText = "Syncing devices…"
  }

  function refreshDevices() {
    if (!root.backendReady) return
    root.client.get("/v1/devices", function(ok, status, data, error) {
      if (!ok) return
      var devices = data && data.devices instanceof Array ? data.devices : []
      root.backendDevices = devices
      if (root.currentDeviceId !== "local") {
        var found = false
        for (var i = 0; i < devices.length; i++)
          if (devices[i].id === root.currentDeviceId) found = true
        if (!found) {
          logic.resetConnectionState()
          root.errorText = "Selected device is unavailable. Use /device local to switch."
        }
      }
    })
  }

  function currentDeviceLabel() {
    if (root.currentDeviceId === "local") return "This device"
    for (var i = 0; i < root.backendDevices.length; i++) {
      var device = root.backendDevices[i]
      if (device && device.id === root.currentDeviceId) return String(device.name || device.id)
    }
    return root.currentDeviceId
  }

  function selectDevice(id) {
    if (id === root.currentDeviceId) return
    root.composer.parkDraft()
    root.media.resetAttachments()
    root.api.setDevice(id)
    root.currentDeviceId = id
    logic.resetConnectionState()
    var previous = root.deviceSessions[id]
    root.lastSession = typeof previous === "string" && root.sessionDevices[previous] === id ? previous : ""
    logic.refreshSelectedService()
  }

  function useDevice(id) {
    var value = String(id || "").trim() || "local"
    if (value !== "local" && !root.backendDevices.some(function(d) { return d.id === value })) {
      root.errorText = "Unknown device: " + value
      return
    }
    logic.selectDevice(value)
    root.saveState()
    root.statusText = "Using " + logic.currentDeviceLabel()
  }

  function showDevices() {
    logic.refreshDevices()
    var lines = []
    for (var i = 0; i < root.backendDevices.length; i++) {
      var device = root.backendDevices[i]
      lines.push((device.online ? "● " : "○ ") + (device.name || device.id)
        + " · " + (device.kind || "opencode")
        + (device.id === root.currentDeviceId ? " · current" : "")
        + (device.error ? " · " + device.error : ""))
    }
    if (lines.length === 0) lines.push("No devices found")
    root.appendInfo("Devices", lines.join("\n"))
  }

  function addDevice(text) {
    var parts = String(text || "").trim().split(/\s+/)
    if (parts.length < 3) {
      root.errorText = "Usage: /device-add <id> [opencode|remote-harness] <url> <credential> [name]"
      return
    }
    var id = parts.shift()
    var kind = "opencode"
    if (["opencode", "remote-harness"].indexOf(parts[0]) >= 0) kind = parts.shift()
    var url = parts.shift()
    var credential = parts.shift()
    var name = parts.join(" ") || id
    logic.pairDevice(id, name, kind, url, credential)
  }

  function pairDevice(id, name, kind, url, credential) {
    root.api.pairDevice(id, name, kind, url, credential, function(ok, error) {
      if (!ok) {
        root.errorText = error || "Could not add device"
        return
      }
      root.statusText = "Added " + name
      logic.refreshDevices()
    })
  }

  function removeDevice(id) {
    var value = String(id || "").trim()
    if (value === "" || value === "local") {
      root.errorText = "Usage: /device-remove <non-local id>"
      return
    }
    root.client.del("/v1/devices/" + encodeURIComponent(value), function(ok, status, data, error) {
      if (!ok) {
        root.errorText = error || "Could not remove device"
        return
      }
      if (root.currentDeviceId === value) logic.useDevice("local")
      logic.refreshDevices()
    })
  }

  function configureRemoteHarness(text) {
    var parts = String(text || "").trim().split(/\s+/)
    if (parts.length !== 2) {
      root.errorText = "Usage: /remote-harness <base-url> <token>"
      return
    }
    logic.pairDevice("remote-harness", "RemoteHarness", "remote-harness", parts[0], parts[1])
  }

  function pullSyncedPreferences() {
    if (!root.backendReady) return
    root.client.getState(function(ok, status, data, error) {
      if (!ok || !data || !data.state) return
      var entry = data.state.preferences
      if (!entry || typeof entry.updatedAt !== "number" || entry.updatedAt <= root.lastSyncAt) return
      var value = entry.value || {}
      root.lastSyncAt = entry.updatedAt
      if (typeof value.notificationsEnabled === "boolean") root.notificationsEnabled = value.notificationsEnabled
      if (typeof value.currentPreset === "string") root.currentPreset = value.currentPreset
      if (typeof value.workspaceDirectory === "string") root.workspaceDirectory = value.workspaceDirectory
      if (typeof value.showAllChats === "boolean") root.showAllChats = value.showAllChats
      if (value.openTabs instanceof Array) root.openTabs = value.openTabs.map(String)
      if (value.tabWidths && typeof value.tabWidths === "object") root.tabWidths = value.tabWidths
      root.appearance.applyThemePrefs(value)
      root.saveState()
    })
  }

  readonly property Timer backendBootTimer: Timer {
    interval: 750
    repeat: true
    onTriggered: {
      root.backendBootTicks += 1
      if (!root.client.ready) {
        root.client.reload()
        root.client.ensureService()
        if (root.backendBootTicks > 20) stop()
      } else {
        logic.refreshBackend()
        stop()
      }
    }
  }

  readonly property Timer serviceRetryTimer: Timer {
    interval: 2000
    repeat: true
    onTriggered: {
      if (!root.client.ready || root.openCodeReady) {
        stop()
        return
      }
      logic.refreshSelectedService()
    }
  }

  readonly property Timer backendHealthTimer: Timer {
    interval: 10000
    repeat: true
    running: true
    onTriggered: logic.refreshBackend()
  }
}
