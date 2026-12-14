import QtQuick

// Refresh the selected session via daemon events with a polling fallback.
QtObject {
  id: logic
  required property var root

  function finishRefresh() {
    root.refreshInFlight = false
    if (root.refreshQueued) {
      root.refreshQueued = false
      Qt.callLater(function() { logic.refresh() })
    }
  }

  function scheduleEventRefresh() {
    if (!logic.eventRefreshTimer.running) logic.eventRefreshTimer.start()
  }

  function refresh() {
    if (root.sessionId === "" || !root.serviceReady) return
    if (root.refreshInFlight) {
      root.refreshQueued = true
      return
    }
    root.refreshInFlight = true
    var serial = root.requestSerial
    var selected = root.modelsController.selectionSerial
    root.api.fetchSession(root.sessionId, function(ok, info, error) {
      if (serial !== root.requestSerial) {
        logic.finishRefresh()
        return
      }
      if (!ok) {
        logic.pollFailed(error)
        logic.finishRefresh()
        return
      }
      if (info && info.model && selected === root.modelsController.selectionSerial)
        root.modelsController.syncSessionModel(info.model)
      root.transcriptView.updateUsage(info)
      root.refreshPermission()
      root.refreshForms()
      root.api.fetchContextUsage(root.sessionId, function(usageOk, usage) {
        if (serial !== root.requestSerial) return
        if (usageOk && usage && usage.estimatedTotal !== undefined)
          root.usageText = root.formatTokens(Number(usage.estimatedTotal)) + " ctx"
      })
      root.api.fetchMessages(root.sessionId, function(messagesOk, data, messagesError) {
        if (serial !== root.requestSerial) {
          logic.finishRefresh()
          return
        }
        if (!messagesOk) {
          logic.pollFailed(messagesError)
          logic.finishRefresh()
          return
        }
        root.pollFailures = 0
        root.syncMessages(data)
        var time = info && info.time ? info.time : null
        var running = info?.status === "running" || (time && time.busy && (!time.idle || time.idle < time.busy))
        if (running) {
          root.busy = true
          root.pollTicks += 1
          logic.pollTimer.interval = root.pollTicks > 10 ? 2000 : 1200
          if (root.eventConnected && !root.sessionId.startsWith("ses-ychat-")) {
            logic.pollTimer.stop()
            logic.eventWatchdog.restart()
          } else if (!logic.pollTimer.running) {
            logic.pollTimer.start()
          }
        } else if (info?.status === "failed") {
          root.notifyOnFinish = false
          root.composer.fail(info.error || "Chat request failed. Check your connection and selected model.")
        } else {
          root.composer.finish()
        }
        logic.finishRefresh()
      })
    })
  }

  function pollFailed(message) {
    root.pollFailures += 1
    if (root.pollFailures >= 3) root.composer.fail(message)
  }

  function setEventLeader(value) {
    var changed = root.eventLeader !== value
    root.eventLeader = value
    if (!value) {
      logic.stopEventStream()
      logic.eventWatchdog.stop()
      root.eventConnected = false
      if (root.busy) logic.pollTimer.start()
      return
    }
    if (changed && root.serviceReady) {
      logic.restartEventStream()
      root.appearance.refreshIcons()
    }
  }

  function stopEventStream() {
    logic.eventRestartTimer.stop()
    root.eventConnected = false
    logic.events.close()
  }

  function restartEventStream() {
    logic.stopEventStream()
    if (root.busy) logic.pollTimer.start()
    if (!root.serviceReady || !root.eventsEnabled || !root.eventLeader) return
    if (!logic.events.open()) logic.eventRestartTimer.restart()
  }

  function handleEventLine(line) {
    var text = String(line || "").replace(/^\s+/, "")
    root.eventLineCount += 1
    root.lastEventLine = text.substring(0, 120)
    if (text.indexOf("data:") !== 0) return
    var payload = text.substring(5).trim()
    if (payload === "") return
    var event = null
    try {
      event = JSON.parse(payload)
    } catch (e) {
      event = null
    }
    if (event) logic.handleEvent(event)
  }

  function handleEvent(event) {
    root.eventConnected = true
    if (logic.eventWatchdog.running) logic.eventWatchdog.restart()
    var type = String(event.type || "")
    var data = event.data || {}
    var sessionId = data.sessionID || ""
    root.lastEventType = type

    if (type === "form.created") {
      if (data.form) root.addPendingForm(data.form)
      return
    }
    if (type === "form.replied" || type === "form.cancelled") {
      root.prompts.removePendingForm(data.id)
      return
    }
    if (type === "permission.asked") {
      root.addPendingPermission(data)
      return
    }
    if (type === "permission.replied") {
      root.prompts.removePendingPermission(data.requestID, sessionId)
      return
    }

    if (sessionId !== "" && sessionId === root.sessionId) {
      if (type === "session.execution.started" || type === "session.status") {
        root.busy = true
        if (data.status && data.status.type === "retry")
          root.statusText = data.status.message || "Retrying…"
        else if (type === "session.execution.started")
          root.statusText = root.i18n.t("thinking")
        if (root.eventConnected) logic.eventWatchdog.restart()
        else if (!logic.pollTimer.running) logic.pollTimer.start()
      } else if (type === "session.execution.succeeded" || type === "session.execution.failed"
                 || type === "session.execution.interrupted" || type === "session.idle") {
        if (type === "session.execution.failed" && data.error)
          root.errorText = data.error.message || "Agent run failed"
        logic.scheduleEventRefresh()
      } else if (type === "session.text.delta" || type === "session.reasoning.delta"
                 || type === "session.tool.called" || type === "session.tool.success"
                 || type === "session.tool.failed" || type === "session.tool.progress") {
        logic.scheduleEventRefresh()
      } else if (type === "session.usage.updated") {
        root.transcriptView.updateUsage(data)
      }
    }

    if (type === "session.created" || type === "session.deleted" || type === "session.renamed" || type === "session.archived") {
      root.refreshSessions()
    } else if (type === "mcp.status.changed" || type === "credential.switched" || type === "integration.updated") {
      root.agentsLoaded = false
      root.commandsLoaded = false
      root.skillsLoaded = false
      root.catalogsLoaded = false
      root.refreshCatalogs()
    } else if (type === "config.updated") {
      root.agentsLoaded = false
      root.commandsLoaded = false
      root.skillsLoaded = false
      root.catalogsLoaded = false
      root.refreshModels()
      root.refreshCatalogs()
    }
  }

  readonly property DeviceEventStream events: DeviceEventStream {
    client: root.client
    device: root.currentDeviceId
    generation: root.serviceGeneration
    onEventLine: function(text) { logic.handleEventLine(text) }
    onStreamEnded: {
      root.eventConnected = false
      if (root.busy) logic.pollTimer.start()
      if (root.eventsEnabled && root.serviceReady && root.eventLeader) logic.eventRestartTimer.restart()
    }
  }

  readonly property Timer pollTimer: Timer {
    interval: 1200
    repeat: true
    triggeredOnStart: false
    onTriggered: logic.refresh()
  }

  readonly property Timer eventRefreshTimer: Timer {
    interval: 600
    onTriggered: logic.refresh()
  }

  readonly property Timer eventWatchdog: Timer {
    interval: 10000
    onTriggered: logic.refresh()
  }

  readonly property Timer eventRestartTimer: Timer {
    interval: 3000
    onTriggered: logic.restartEventStream()
  }
}
