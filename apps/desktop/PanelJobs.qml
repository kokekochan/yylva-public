import QtQuick
import "Security.js" as Security

// Background session views, model comparisons, replay and full-text search.
QtObject {
  id: logic
  required property var root

  function replayCurrent() {
    if (root.sessionId === "") {
      root.errorText = "No chat to replay"
      return
    }
    root.api.fetchMessages(root.sessionId, function(ok, data, error) {
      if (!ok) {
        root.errorText = error
        return
      }
      var items = data && data.data instanceof Array ? data.data : []
      var prompts = []
      for (var i = 0; i < items.length; i++)
        if (items[i].type === "user" && typeof items[i].text === "string") prompts.push(items[i].text)
      if (prompts.length === 0) {
        root.errorText = "No prompts to replay"
        return
      }
      root.resetChat()
      for (var j = 0; j < prompts.length; j++) root.sendText(prompts[j], false)
    })
  }

  function findAllChats(query, retried) {
    var value = String(query || "").trim()
    if (value === "") {
      root.errorText = "Usage: /find <text>"
      return
    }
    if (!root.opened) root.open()
    if (root.allSessions.length === 0 && !retried) {
      root.api.listSessions(20, function(ok, data) {
        if (!ok) {
          root.errorText = "Could not list chats"
          return
        }
        root.allSessions = data && data.data instanceof Array ? data.data : []
        root.sessions.applySessionFilter()
        logic.findAllChats(value, true)
      })
      return
    }
    var sessions = root.allSessions.slice(0, 20)
    if (sessions.length === 0) {
      root.errorText = "No chats to search"
      return
    }

    var needle = value.toLowerCase()
    var results = []
    var pending = sessions.length
    root.statusText = "Searching " + sessions.length + " chats…"

    function finishOne() {
      pending -= 1
      if (pending > 0) return
      root.statusText = ""
      if (results.length === 0) {
        root.appendInfo("Search", "No matches for " + value)
        return
      }
      root.appendInfo("Search", results.slice(0, 30).join("\n\n"))
    }

    function searchSession(session) {
      var owner = session._deviceId || root.sessionDevices[session.id] || root.currentDeviceId
      root.api.fetchDeviceMessages(owner, session.id, function(ok, data) {
        if (ok) {
          var items = data && data.data instanceof Array ? data.data : []
          for (var i = 0; i < items.length; i++) {
            var message = items[i]
            var text = ""
            if (message.type === "user") text = message.text || ""
            else if (message.type === "assistant") {
              var parts = message.content || []
              var chunks = []
              for (var j = 0; j < parts.length; j++)
                if (parts[j].type === "text" && typeof parts[j].text === "string") chunks.push(parts[j].text)
              text = chunks.join("\n")
            }
            var index = text.toLowerCase().indexOf(needle)
            if (index >= 0) {
              var start = Math.max(0, index - 60)
              var snippet = text.substring(start, Math.min(text.length, index + 160))
              results.push((session.title || session.id) + ": " + Security.redact(snippet))
            }
          }
        }
        finishOne()
      })
    }

    for (var i = 0; i < sessions.length; i++) searchSession(sessions[i])
  }

  // ---------------------------------------------------------------- jobs

  function startBackground(prompt, label, modelRef, compareId, compareRole) {
    var body = String(prompt || "").trim()
    if (body === "") {
      root.errorText = "Usage: /background <prompt>"
      return
    }
    const problem = root.modelsController.routeProblem(true)
    if (problem || root.modelsController.chatOnly || root.modelsController.isChatOnly(modelRef?.providerID)) {
      root.errorText = problem || "Chat-only connections do not support background jobs. Choose a managed provider."
      return
    }
    var spec = {
      title: label + ": " + body.substring(0, 48),
      model: modelRef || root.currentModelRef(),
      location: root.workspaceDirectory
    }
    if (root.currentAgent !== "") spec.agent = root.currentAgent
    root.api.createSession(spec, function(ok, id, error) {
      if (!ok) {
        root.errorText = error
        return
      }
      root.api.sendPrompt(id, body, [], function(sent, promptError) {
        if (!sent) {
          root.errorText = promptError
          return
        }
        var jobs = root.backgroundJobs.slice()
        jobs.push({
          id: ++root.jobSerial,
          deviceId: root.currentDeviceId,
          sessionId: id,
          title: spec.title,
          status: "running",
          result: "",
          compareId: compareId || "",
          compareRole: compareRole || "",
          reported: false
        })
        root.backgroundJobs = jobs.slice(-10)
        logic.jobTimer.running = true
        root.notify("Background job started")
      })
    })
  }

  function showJobs() {
    if (!root.opened) root.open()
    if (root.backgroundJobs.length === 0) {
      root.appendInfo("Jobs", "No background jobs")
      return
    }
    var lines = []
    for (var i = 0; i < root.backgroundJobs.length; i++) {
      var job = root.backgroundJobs[i]
      lines.push("#" + job.id + " " + job.status + " — " + job.title)
      if (job.result !== "") lines.push(job.result)
    }
    root.appendInfo("Jobs", lines.join("\n\n"))
  }

  function pollJobs() {
    var running = 0
    for (var i = 0; i < root.backgroundJobs.length; i++) {
      var job = root.backgroundJobs[i]
      if (job.status !== "running" || job.deviceId !== root.currentDeviceId) continue
      running += 1
      logic.pollJob(job)
    }
    if (running === 0) logic.jobTimer.running = false
  }

  function pollJob(job) {
    root.api.fetchSession(job.sessionId, function(ok, info) {
      if (!ok) return
      var time = info && info.time ? info.time : null
      var done = time && time.busy && time.idle && time.idle >= time.busy
      if (!done) return
      root.api.fetchMessages(job.sessionId, function(messagesOk, data) {
        if (!messagesOk) return
        var items = data && data.data instanceof Array ? data.data : []
        var text = ""
        for (var i = items.length - 1; i >= 0; i--) {
          if (items[i].type !== "assistant") continue
          var parts = items[i].content || []
          var chunks = []
          for (var j = 0; j < parts.length; j++)
            if (parts[j].type === "text" && typeof parts[j].text === "string") chunks.push(parts[j].text)
          text = chunks.join("\n\n")
          if (text !== "") break
        }
        var jobs = root.backgroundJobs.slice()
        for (var k = 0; k < jobs.length; k++) {
          if (jobs[k].id === job.id) {
            jobs[k].status = "done"
            jobs[k].result = Security.redact(text).substring(0, 12000)
          }
        }
        root.backgroundJobs = jobs
        root.notify("Background job finished: " + job.title)
        if (job.compareId) logic.checkCompare(job.compareId)
      })
    })
  }

  function compareModels(prompt) {
    var body = String(prompt || "").trim()
    if (body === "") {
      root.errorText = "Usage: /compare <prompt>"
      return
    }
    var first = root.currentModelRef()
    var second = null
    for (var i = 0; i < root.allModelRows.length; i++) {
      var row = root.allModelRows[i]
      if (row.kind === "model" && row.value !== root.currentModelKey
          && !root.modelsController.isChatOnly(row.providerID)) {
        second = { providerID: row.providerID, id: row.modelID, variant: row.variant }
        break
      }
    }
    if (!first || !second) {
      root.errorText = "Need two models to compare"
      return
    }
    var compareId = "compare-" + Date.now()
    logic.startBackground(body, "Compare A", first, compareId, "A")
    logic.startBackground(body, "Compare B", second, compareId, "B")
  }

  function checkCompare(compareId) {
    var pair = []
    for (var i = 0; i < root.backgroundJobs.length; i++) {
      var job = root.backgroundJobs[i]
      if (job.compareId === compareId) pair.push(job)
    }
    if (pair.length < 2 || pair[0].status !== "done" || pair[1].status !== "done") return
    if (pair[0].reported) return
    pair[0].reported = true
    pair[1].reported = true
    root.backgroundJobs = root.backgroundJobs.slice()
    var a = pair[0].compareRole === "A" ? pair[0] : pair[1]
    var b = pair[0].compareRole === "A" ? pair[1] : pair[0]
    root.appendInfo("Compare", "A — " + a.title + "\n" + a.result + "\n\nB — " + b.title + "\n" + b.result)
    root.notify("Comparison ready")
  }

  readonly property Timer jobTimer: Timer {
    interval: 4000
    repeat: true
    running: false
    onTriggered: logic.pollJobs()
  }
}
