import QtQuick
import Quickshell
import Quickshell.Io
import qs.Commons
import "Security.js" as Security

// Prompt sending, queue, stop, reset, retry and clipboard export.
QtObject {
  id: logic
  required property var root

  function sendFromInput() {
    if (!root.panelContent || !root.panelContent.input) return
    var input = root.panelContent.input
    var text = String(input.text || "")
    if (text.trim() === "" && root.imageAttachments.length === 0 && !root.media.images.busy) return
    if (text.trim().charAt(0) === "/") {
      input.text = ""
      root.runSlashCommand(text)
      return
    }
    // Keep unsent text and attachments editable when a local guard refuses.
    if (logic.sendText(text.trim() === "" ? "Describe this image." : text, false))
      input.text = ""
  }

  function sendText(text, fromQueue, queuedFiles) {
    if (!fromQueue && root.managerView !== "chat") root.showChat()
    if (!fromQueue && (root.media.images.busy || root.media.readingAttachment || root.media.readingClipboard)) {
      root.errorText = "Wait for the attachment to finish loading"
      return false
    }
    const problem = root.modelsController.routeProblem(!root.sessionId)
    if (problem) {
      root.errorText = problem
      return false
    }
    var body = String(text || "")
    if (body.trim() === "") return false
    if (!fromQueue && body.length > root.maxInputChars) {
      root.errorText = "Limit each message to " + root.maxInputChars + " characters"
      return false
    }

    var files = queuedFiles || []
    if (!fromQueue && root.imageAttachments.length > 0) {
      if (!root.currentModelSupportsImages()) {
        root.errorText = "The selected model does not accept images"
        return false
      }
      files = []
      for (var f = 0; f < root.imageAttachments.length; f++) {
        var image = root.imageAttachments[f]
        files.push({ uri: image.dataUrl, name: image.name, source: { type: "inline" } })
      }
      root.imageAttachments = []
    }

    if (!fromQueue) root.preferences.pushHistory(body)

    // Snapshot context at enqueue time. Files attached to a subsequent
    // draft must never be consumed when this queued prompt eventually runs.
    var outgoing = body
    if (!fromQueue && root.attachments.length > 0) {
      var context = ""
      for (var a = 0; a < root.attachments.length; a++)
        context += "File: " + root.attachments[a].path + "\n```\n" + root.attachments[a].text + "\n```\n\n"
      outgoing = context + outgoing
      root.attachments = []
    }

    root.errorText = ""
    if (root.busy) {
      if (fromQueue) return false
      root.promptQueue = root.promptQueue.concat([{ text: outgoing, files: files }])
      root.notifyOnFinish = true
      root.statusText = "Queued: " + root.promptQueue.length
      return true
    }

    root.busy = true
    root.pollFailures = 0
    root.notifyOnFinish = true
    root.statusText = root.i18n.t("connecting")
    root.requestSerial += 1
    var serial = root.requestSerial
    root.pendingUser = outgoing
    root.pendingImages = files.map(function(image) {
      return { uri: image.uri, name: image.name }
    })

    root.messageModel.append({ who: root.i18n.t("you"), body: root.clip(outgoing), kind: "user", images: root.pendingImages })
    root.transcriptView.trimMessages()

    if (root.sessionId === "") {
      var spec = {
        model: root.currentModelRef(),
        location: root.workspaceDirectory
      }
      if (root.currentAgent !== "") spec.agent = root.currentAgent
      root.api.createSession(spec, function(ok, id, error) {
        if (serial !== root.requestSerial) return
        if (!ok || id === "") {
          logic.fail(error)
          return
        }
        root.sessionId = id
        root.preferences.rememberSession(id)
        root.sessions.rememberSessionOwner(id)
        root.sessionModels[id] = root.currentModelKey
        root.saveState()
        logic.deliver(outgoing, serial, files)
      })
    } else {
      logic.deliver(outgoing, serial, files)
    }
    return true
  }

  function deliver(body, serial, files) {
    if (serial !== root.requestSerial) return
    // Only an explicit picker action changes a session's route. In
    // particular, a missing or stale desktop cache is not a switch request.
    root.statusText = root.i18n.t("thinking")
    root.pollTicks = 0
    root.activity.pollTimer.interval = 1200
    root.api.sendPrompt(root.sessionId, body, files || [], function(ok, error) {
      if (serial !== root.requestSerial) return
      if (!ok) {
        logic.fail(error)
        return
      }
      if (root.eventConnected && !root.sessionId.startsWith("ses-ychat-")) {
        root.activity.eventWatchdog.restart()
      } else {
        root.activity.pollTimer.start()
      }
    })
  }

  function fail(message) {
    root.busy = false
    root.statusText = ""
    root.activityText = ""
    root.errorText = message || root.i18n.t("error")
    root.activity.pollTimer.stop()
    root.activity.eventWatchdog.stop()
    root.activity.eventRefreshTimer.stop()
    root.messageModel.append({ who: root.i18n.t("agent"), body: root.errorText, kind: "error", images: [] })
    root.transcriptView.trimMessages()
  }

  function finish() {
    root.busy = false
    root.pendingUser = ""
    root.pendingImages = []
    root.activityText = ""
    root.statusText = ""
    root.pollTicks = 0
    root.activity.pollTimer.stop()
    root.activity.eventWatchdog.stop()
    root.activity.eventRefreshTimer.stop()

    if (root.promptQueue.length > 0) {
      var next = root.promptQueue[0]
      if (logic.sendText(next.text, true, next.files))
        root.promptQueue = root.promptQueue.slice(1)
      return
    }

    if (root.notifyOnFinish) {
      root.notifyOnFinish = false
      if (!root.opened) root.notify("Reply ready")
    }
    root.refreshSessions()
    root.saveState()
  }

  function stopCurrent() {
    root.promptQueue = []
    root.notifyOnFinish = false
    root.activity.pollTimer.stop()
    root.activity.eventWatchdog.stop()
    root.activity.eventRefreshTimer.stop()
    if (root.sessionId !== "" && root.busy && root.serviceReady) {
      var sid = root.sessionId
      var serial = root.requestSerial
      root.statusText = "Requesting stop…"
      root.api.interruptSession(sid, function(ok, error) {
        if (serial !== root.requestSerial || sid !== root.sessionId) return
        if (!ok) {
          root.errorText = error || "Stop was not confirmed"
          root.statusText = "Stop unconfirmed"
          root.activity.pollTimer.restart()
          return
        }
        root.busy = false
        root.statusText = "Stop acknowledged"
        root.activityText = ""
        root.refreshSessions()
      })
      return
    }
    root.busy = false
    root.statusText = "Stopped locally"
    root.activityText = ""
    root.refreshSessions()
  }

  function clearInput() {
    if (root.panelContent && root.panelContent.input)
      root.panelContent.input.text = ""
  }

  // Eight recent unsent drafts, local to this panel. They never enter
  // history, preferences, a queued request or another device's composer.
  property var drafts: []
  readonly property var restorableDraft: {
    const input = root.panelContent?.input
    if (!input || input.text || root.managerView !== "chat" || !drafts.length
        || root.attachments.length || root.imageAttachments.length
        || root.media.images.busy || root.media.readingAttachment || root.media.readingClipboard) return null
    return drafts.find(d => d.device === root.currentDeviceId && d.workspace === root.workspaceDirectory
      && (!root.sessionId || d.session === root.sessionId)
      && (!d.session || !root.sessionDevices[d.session] || root.sessionDevices[d.session] === d.device)) || null
  }

  function parkDraft() {
    const input = root.panelContent?.input
    const text = input?.text || ""
    if ((text.trim() || root.attachments.length || root.imageAttachments.length)
        && !Security.sensitiveCommand(text) && Security.redact(text) === text) {
      const draft = { device: root.currentDeviceId, workspace: root.workspaceDirectory,
        session: root.sessionId, text, cursor: input?.cursorPosition ?? text.length,
        files: root.attachments.slice(), images: root.imageAttachments.slice() }
      drafts = [draft].concat(drafts).slice(0, 8)
    }
    root.historyDraft = ""
    root.historyIndex = -1
    clearInput()
  }

  function restoreDraft() {
    const draft = restorableDraft
    if (!draft) return
    // Never attach a previous draft automatically when opening a session.
    // A continuation command can send its own prompt immediately afterwards.
    if (draft.session !== root.sessionId) root.openSession(draft.session)
    if (root.sessionId !== draft.session || draft !== restorableDraft) return
    drafts = drafts.filter(d => d !== draft)
    root.attachments = draft.files
    root.imageAttachments = draft.images
    root.panelContent.input.text = draft.text
    root.panelContent.input.cursorPosition = draft.cursor
    root.focusComposer()
  }

  function resetChat() {
    logic.parkDraft()
    root.showChat()
    root.scope.reset()
    root.restoreDone = true
    root.requestSerial += 1
    root.activity.pollTimer.stop()
    root.activity.eventWatchdog.stop()
    root.activity.eventRefreshTimer.stop()
    // A fresh tab is local navigation. Stopping a session remains explicit.
    root.busy = false
    root.sessionId = ""
    if (root.modelsController?.restoreDefault) root.modelsController.restoreDefault()
    root.preferences.rememberSession("")
    root.pendingDeleteId = ""
    root.pendingUser = ""
    root.pendingImages = []
    root.promptQueue = []
    root.notifyOnFinish = false
    root.pendingPermission = null
    root.pendingPermissions = []
    root.pendingForms = []
    root.statusText = ""
    root.activityText = ""
    root.usageText = ""
    root.errorText = ""
    root.pollFailures = 0
    root.media.resetAttachments()
    root.messageModel.clear()
    root.messageSignature = ""
    root.saveState()
    root.refreshSessions()
  }

  function retryLast() {
    var last = ""
    for (var i = root.messageModel.count - 1; i >= 0; i--) {
      if (root.messageModel.get(i).kind === "user") {
        last = root.messageModel.get(i).body
        break
      }
    }
    if (last === "" && root.promptHistory.length > 0) last = root.promptHistory[root.promptHistory.length - 1]
    if (last !== "") logic.sendText(last, false)
  }

  function clearQueue() {
    root.promptQueue = []
    root.statusText = ""
  }

  function clearView() {
    root.messageModel.clear()
    root.messageSignature = ""
    root.errorText = ""
    root.activityText = ""
    root.statusText = ""
  }

  function compactSession() {
    if (root.sessionId === "") return
    root.statusText = "Compacting…"
    root.api.compactSession(root.sessionId, function(ok, error) {
      if (!ok) root.errorText = error
      else root.statusText = "Compaction queued"
    })
  }

  function copyLastAnswer() {
    var last = ""
    for (var i = root.messageModel.count - 1; i >= 0; i--) {
      if (root.messageModel.get(i).kind === "assistant") {
        last = root.messageModel.get(i).body
        break
      }
    }
    if (last === "") return
    Quickshell.execDetached(["bash", "-c", "printf %s " + Util.shellQuote(last) + " | wl-copy"])
    root.statusText = "Copied last answer"
  }

  function exportChat() {
    var lines = ["# yylva_ chat", ""]
    for (var i = 0; i < root.messageModel.count; i++) {
      var message = root.messageModel.get(i)
      lines.push("## " + message.who)
      lines.push("")
      lines.push(message.body)
      lines.push("")
    }
    var path = root.stateDir + "/chat-" + Date.now() + ".md"
    logic.exportFile.path = path
    logic.exportFile.setText(lines.join("\n"))
    root.statusText = "Exported to " + path
  }

  readonly property FileView exportFile: FileView {
    atomicWrites: true
    printErrors: false
  }
}
