import QtQuick
import qs.Commons as Commons

// Session lists, history, tab selection and ownership by device.
QtObject {
  id: logic
  required property var root

  function continueLast(prompt) {
    root.restoreDone = true
    if (!root.opened) root.open()
    const serial = root.requestSerial
    root.api.listSessions(100, function(ok, data) {
      if (serial !== root.requestSerial) return
      if (!ok) {
        root.errorText = "Could not list sessions"
        return
      }
      var sessions = data && data.data instanceof Array ? data.data : []
      var latest = null
      for (var i = 0; i < sessions.length; i++) {
        var session = sessions[i]
        if (!session || typeof session.id !== "string" || session.parentID) continue
        if (!latest) {
          latest = session
          continue
        }
        var currentTime = session.time && session.time.updated ? Number(session.time.updated) : 0
        var latestTime = latest.time && latest.time.updated ? Number(latest.time.updated) : 0
        if (currentTime > latestTime) latest = session
      }
      if (!latest) {
        root.statusText = "No session to continue"
        return
      }
      logic.openSession(latest.id)
      root.statusText = "Continuing " + (latest.title || latest.id)
      var pending = String(prompt || "")
      if (pending !== "") {
        var binding = root.serviceGeneration
        const request = root.requestSerial
        Qt.callLater(function() {
          if (binding !== root.serviceGeneration || request !== root.requestSerial || root.sessionId !== latest.id) return
          root.sendText(pending, false)
        })
      }
    })
  }

  function refreshSessions() {
    var serial = root.serviceGeneration
    var limit = root.showAllChats ? 500 : 200
    // One history across every paired machine. Sessions still execute on the
    // device that owns them; opening one switches the daemon target.
    if (root.backendReady) {
      root.client.aggregateSessions(limit, function(ok, status, data, error) {
        if (serial !== root.serviceGeneration) return
        if (ok && data && data.devices instanceof Array) logic.applyDeviceSessions(data.devices)
        else logic.refreshLocalSessions(serial)
      })
      return
    }
    logic.refreshLocalSessions(serial)
  }

  function refreshLocalSessions(serial) {
    if (!root.serviceReady) return
    var deviceId = root.currentDeviceId || "local"
    root.api.listSessions(root.showAllChats ? 500 : 200, function(ok, data) {
      if (serial !== root.serviceGeneration) return
      if (!ok) return
      var sessions = data && data.data instanceof Array ? data.data : []
      var map = {}
      for (var key in root.sessionDevices) map[key] = root.sessionDevices[key]
      for (var i = 0; i < sessions.length; i++) {
        var session = sessions[i]
        if (!session || typeof session.id !== "string") continue
        var copy = {}
        for (var field in session) copy[field] = session[field]
        if (!copy.time && (copy.created_at || copy.updated_at)) {
          copy.time = { created: Number(copy.created_at || 0), updated: Number(copy.updated_at || 0) }
        }
        if (!copy.location && copy.workspace) copy.location = { directory: copy.workspace }
        if (!copy.parentID && copy.parent_id) copy.parentID = copy.parent_id
        copy._deviceId = deviceId
        copy._deviceName = logic.deviceNameFor(deviceId)
        copy._deviceOnline = true
        sessions[i] = copy
        map[session.id] = deviceId
      }
      root.sessionDevices = map
      root.allSessions = sessions
      logic.applySessionFilter()
    })
  }

  function applyDeviceSessions(blocks) {
    var sessions = []
    var indexes = {}
    var map = {}
    for (var key in root.sessionDevices) map[key] = root.sessionDevices[key]
    for (var b = 0; b < blocks.length; b++) {
      var block = blocks[b]
      if (!block || typeof block !== "object") continue
      var device = block.device || {}
      var deviceId = typeof device.id === "string" && device.id !== "" ? device.id : "local"
      var deviceName = String(device.name || deviceId)
      var list = block.sessions instanceof Array ? block.sessions : []
      for (var i = 0; i < list.length; i++) {
        var session = list[i]
        if (!session || typeof session.id !== "string") continue
        var copy = {}
        for (var field in session) copy[field] = session[field]
        if (!copy.time && (copy.created_at || copy.updated_at)) {
          copy.time = { created: Number(copy.created_at || 0), updated: Number(copy.updated_at || 0) }
        }
        if (!copy.location && copy.workspace) copy.location = { directory: copy.workspace }
        if (!copy.parentID && copy.parent_id) copy.parentID = copy.parent_id
        copy._deviceId = deviceId
        copy._deviceName = deviceName
        copy._deviceOnline = block.ok !== false
        if (indexes[session.id] === undefined) {
          indexes[session.id] = sessions.length
          sessions.push(copy)
          map[session.id] = deviceId
        } else if (deviceId === "local") {
          // Session IDs are globally unique in normal use. If a copied session
          // exists on both machines, prefer the local copy.
          sessions[indexes[session.id]] = copy
          map[session.id] = deviceId
        }
      }
    }
    root.sessionDevices = map
    root.allSessions = sessions
    logic.applySessionFilter()
  }

  function deviceNameFor(id) {
    if (id === "local") return "This device"
    for (var i = 0; i < root.backendDevices.length; i++) {
      var device = root.backendDevices[i]
      if (device && device.id === id) return String(device.name || device.id)
    }
    return String(id || "This device")
  }

  function rememberSessionOwner(id) {
    if (!id) return
    var owners = {}
    for (var key in root.sessionDevices) owners[key] = root.sessionDevices[key]
    owners[id] = root.currentDeviceId || "local"
    root.sessionDevices = owners
  }

  function applySessionFilter() {
    var query = root.searchQuery.trim().toLowerCase()
    var cutoff = Date.now() - 90 * 24 * 60 * 60 * 1000
    var rows = []
    for (var i = 0; i < root.allSessions.length; i++) {
      var session = root.allSessions[i]
      if (!session || typeof session.id !== "string") continue
      if (session.parentID) continue
      var updated = session.time && session.time.updated ? Number(session.time.updated) : 0
      if (!root.showAllChats && updated > 0 && updated < cutoff) continue
      var title = typeof session.title === "string" && session.title !== "" ? session.title : root.i18n.t("newSession")
      if (query !== "" && title.toLowerCase().indexOf(query) < 0) continue
      var deviceId = typeof session._deviceId === "string" ? session._deviceId : (root.sessionDevices[session.id] || "local")
      var deviceName = typeof session._deviceName === "string" ? session._deviceName : logic.deviceNameFor(deviceId)
      rows.push({
        id: session.id,
        title: title,
        updated: updated,
        pinned: root.pinnedSessions.indexOf(session.id) >= 0,
        deviceId: deviceId,
        deviceName: deviceName,
        deviceOnline: session._deviceOnline !== false,
        tooltip: title + "\n" + deviceName + (updated > 0 ? "\n" + new Date(updated).toLocaleString(Qt.locale(Commons.I18n.formatLocale)) : "")
      })
    }

    rows.sort(function(a, b) {
      if (a.pinned !== b.pinned) return a.pinned ? -1 : 1
      return b.updated - a.updated
    })
    root.chatSessions = rows.slice(0, root.showAllChats ? 500 : 100)
  }

  function toggleAllChats() {
    root.showAllChats = !root.showAllChats
    root.saveState()
    logic.refreshSessions()
  }

  function clearActionsForSession(sessionId) {
    if (sessionId === "") return
    var forms = []
    for (var i = 0; i < root.pendingForms.length; i++)
      if (root.prompts.actionSessionId(root.pendingForms[i]) !== sessionId) forms.push(root.pendingForms[i])
    root.pendingForms = forms
    var permissions = []
    for (var p = 0; p < root.pendingPermissions.length; p++)
      if (root.prompts.actionSessionId(root.pendingPermissions[p]) !== sessionId) permissions.push(root.pendingPermissions[p])
    root.pendingPermissions = permissions
    root.prompts.syncPendingActions()
  }

  function tabTitle(id) {
    var lists = [root.chatSessions, root.allSessions]
    for (var l = 0; l < lists.length; l++) {
      var list = lists[l] || []
      for (var i = 0; i < list.length; i++)
        if (list[i] && list[i].id === id) return String(list[i].title || "Chat")
    }
    return "Chat"
  }

  function ensureTab(id) {
    if (!id || root.openTabs.indexOf(id) >= 0) return
    var tabs = root.openTabs.slice()
    tabs.push(id)
    if (tabs.length > 20) tabs = tabs.slice(tabs.length - 20)
    root.openTabs = tabs
    root.saveState()
  }

  function closeTab(id) {
    var index = root.openTabs.indexOf(id)
    if (index < 0) return
    var tabs = root.openTabs.slice()
    tabs.splice(index, 1)
    root.openTabs = tabs
    root.saveState()
    if (id !== root.sessionId) return
    if (tabs.length > 0) logic.openSession(tabs[Math.min(index, tabs.length - 1)])
    else root.resetChat()
  }

  function tabWidth(id) {
    var value = Number(root.tabWidths[id] || 150)
    return Math.max(92, Math.min(340, isFinite(value) ? value : 150))
  }

  function setTabWidth(id, width) {
    var next = {}
    for (var key in root.tabWidths) next[key] = root.tabWidths[key]
    next[id] = Math.max(92, Math.min(340, Math.round(width)))
    root.tabWidths = next
    root.saveState()
  }

  function openSession(id, restore) {
    if (!id) return
    if (!restore) root.showChat()
    var owner = root.sessionDevices[id] || root.currentDeviceId || "local"
    if (owner !== root.currentDeviceId) {
      var found = owner === "local"
      if (!found) {
        for (var d = 0; d < root.backendDevices.length; d++) {
          if (root.backendDevices[d] && root.backendDevices[d].id === owner) {
            found = true
            break
          }
        }
      }
      if (!found) {
        root.errorText = "Session device is unavailable: " + logic.deviceNameFor(owner)
        return
      }
      root.useDevice(owner)
    }
    if (!root.sessionDevices[id]) {
      var owners = {}
      for (var key in root.sessionDevices) owners[key] = root.sessionDevices[key]
      owners[id] = root.currentDeviceId
      root.sessionDevices = owners
    }
    logic.ensureTab(id)
    var previous = root.sessionId
    if (previous !== id) {
      root.composer.parkDraft()
      root.media.resetAttachments()
    }
    root.requestSerial += 1
    root.activity.pollTimer.stop()
    root.activity.eventRefreshTimer.stop()
    root.busy = false
    if (previous !== "" && previous !== id) logic.clearActionsForSession(previous)
    root.sessionId = id
    // Some backends omit the model on session detail. Never attribute a
    // resumed conversation to the previously viewed chat's provider.
    if (previous !== id) root.modelsController.clearSelection()
    root.preferences.rememberSession(id)
    root.pendingUser = ""
    root.pendingImages = []
    root.statusText = ""
    root.activityText = ""
    root.usageText = ""
    root.errorText = ""
    root.promptQueue = []
    root.prompts.syncPendingActions()
    root.notifyOnFinish = false
    root.pollTicks = 0
    root.activity.pollTimer.interval = 1200
    root.messageModel.clear()
    root.messageSignature = ""
    root.saveState()
    root.busy = true
    root.statusText = root.i18n.t("thinking")
    if (root.eventConnected) root.activity.eventWatchdog.restart()
    else root.activity.pollTimer.start()
    root.refresh()
  }

  function nextChat(delta) {
    if (root.chatSessions.length === 0) return
    var index = -1
    for (var i = 0; i < root.chatSessions.length; i++) {
      if (root.chatSessions[i].id === root.sessionId) {
        index = i
        break
      }
    }
    var next = index < 0 ? 0 : (index + delta + root.chatSessions.length) % root.chatSessions.length
    logic.openSession(root.chatSessions[next].id)
  }

  function pinCurrentSession() {
    if (root.sessionId === "") return
    var pins = root.pinnedSessions.slice()
    var index = pins.indexOf(root.sessionId)
    if (index >= 0) pins.splice(index, 1)
    else pins.push(root.sessionId)
    root.pinnedSessions = pins
    root.saveState()
    logic.applySessionFilter()
  }

  function renameCurrentSession(title) {
    if (root.sessionId === "") return
    var value = String(title || "").trim()
    if (value === "") {
      root.errorText = "Usage: /rename <title>"
      return
    }
    root.api.renameSession(root.sessionId, value, function(ok, error) {
      if (!ok) {
        root.errorText = error
        return
      }
      logic.refreshSessions()
    })
  }

  function forkCurrentSession() {
    if (root.sessionId === "") return
    const serial = root.requestSerial
    root.api.forkSession(root.sessionId, function(ok, id, error) {
      if (serial !== root.requestSerial) return
      if (!ok) {
        root.errorText = error
        return
      }
      logic.openSession(id)
    })
  }

  function deleteCurrentSession() {
    if (root.sessionId === "") return
    var now = Date.now()
    if (root.pendingDeleteId !== root.sessionId || now - root.pendingDeleteAt > 10000) {
      root.pendingDeleteId = root.sessionId
      root.pendingDeleteAt = now
      root.statusText = "Run /delete again within 10s to delete this chat"
      return
    }
    var id = root.sessionId
    const device = root.currentDeviceId
    root.api.deleteSession(id, function(ok, error) {
      if (!ok) {
        if (root.currentDeviceId === device && root.sessionId === id) root.errorText = error
        return
      }
      if (root.currentDeviceId === device && root.pendingDeleteId === id) root.pendingDeleteId = ""
      if (!root.sessionDevices[id] || root.sessionDevices[id] === device)
        root.openTabs = root.openTabs.filter(function(tab) { return tab !== id })
      if (root.currentDeviceId === device && root.sessionId === id) root.resetChat()
      root.composer.drafts = root.composer.drafts.filter(d => d.device !== device || d.session !== id)
      logic.refreshSessions()
    })
  }

  function archiveCurrentSession(archived) {
    if (root.sessionId === "") return
    var flag = archived !== false
    root.api.archiveSession(root.sessionId, flag, function(ok, error) {
      if (!ok) root.errorText = error
      else root.statusText = flag ? "Chat archived" : "Chat restored"
    })
  }
}
