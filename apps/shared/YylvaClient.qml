import QtQuick
import QtCore
import Quickshell
import Quickshell.Io

// Shared daemon transport for desktop and Agents. QML never reads OpenCode's
// credentials: it discovers yylva-d's mode-0600 runtime file and uses the
// daemon's bearer token for all execution and session operations.
QtObject {
  id: root

  readonly property string runtimePath: {
    var explicit = Quickshell.env("YYLVA_RUNTIME_FILE") || ""
    if (explicit !== "") return explicit
    var runtime = Quickshell.env("XDG_RUNTIME_DIR") || ""
    if (runtime !== "") return runtime + "/yylva/daemon.json"
    var state = Quickshell.env("XDG_STATE_HOME") || decodeURIComponent(
      StandardPaths.writableLocation(StandardPaths.GenericStateLocation).toString().replace(/^file:\/\//, ""))
    return state + "/yylva/run/daemon.json"
  }
  readonly property string serviceName: Quickshell.env("YYLVA_SERVICE_NAME") || "yylva-d.service"
  readonly property int supportedProtocol: 10

  property bool ready: false
  property string baseUrl: ""
  property string token: ""
  property int protocol: 0
  property int connectionGeneration: 0
  property string lastError: ""
  property var sharedState: ({})
  property var capabilities: ({})
  property int revision: 0

  signal connectionChanged()
  signal stateChanged()

  function reload() { runtimeFile.reload() }

  function ensureService() {
    if (Quickshell.env("YYLVA_NO_AUTOSTART") === "1") return
    Quickshell.execDetached(["systemctl", "--user", "start", root.serviceName])
  }

  function requestId(prefix) {
    return (prefix || "req") + "-" + Date.now().toString(36) + "-" + Math.random().toString(16).slice(2)
  }

  function request(method, path, body, done) {
    if (!root.ready || root.protocol !== root.supportedProtocol || !root.baseUrl || !root.token) {
      if (done) Qt.callLater(function() { done(false, 0, null, root.lastError || "yylva daemon unavailable") })
      return
    }
    var xhr = new XMLHttpRequest()
    var generation = root.connectionGeneration
    var settled = false
    function finish(ok, status, data, error) {
      if (settled) return
      settled = true
      if (done) Qt.callLater(function() {
        if (generation === root.connectionGeneration) done(ok, status, data, error)
      })
    }
    xhr.open(method, root.baseUrl + path, true)
    xhr.setRequestHeader("Authorization", "Bearer " + root.token)
    xhr.setRequestHeader("Accept", "application/json")
    if (body !== null && body !== undefined) xhr.setRequestHeader("Content-Type", "application/json")
    xhr.onreadystatechange = function() {
      if (xhr.readyState !== 4) return
      var text = xhr.responseText || ""
      if (text.length > 8 * 1024 * 1024) {
        finish(false, xhr.status, null, "Response too large")
        return
      }
      var data = null
      if (text !== "") {
        try { data = JSON.parse(text) } catch (e) {
          finish(false, xhr.status, null, "Invalid daemon response")
          return
        }
      }
      if (xhr.status < 200 || xhr.status >= 300) {
        var message = data && (data.error || data.message) ? String(data.error || data.message) : (xhr.status > 0 ? "HTTP " + xhr.status : "Request failed")
        finish(false, xhr.status, data, message)
        return
      }
      finish(true, xhr.status, data, "")
    }
    xhr.onerror = function() { finish(false, 0, null, "Daemon network error") }
    xhr.ontimeout = function() { finish(false, 0, null, "Daemon request timed out") }
    xhr.timeout = 60000
    xhr.send(body !== null && body !== undefined ? JSON.stringify(body) : null)
  }

  function get(path, done) { request("GET", path, null, done) }
  function post(path, body, done) { request("POST", path, body || {}, done) }
  function put(path, body, done) { request("PUT", path, body || {}, done) }
  function patch(path, body, done) { request("PATCH", path, body || {}, done) }
  function del(path, done) { request("DELETE", path, null, done) }

  function openCodeOperation(device, operation, done, requestId) {
    root.post("/v1/opencode/operations", {
      deviceId: device,
      requestId: requestId || root.requestId("opencode"),
      operation: operation
    }, done)
  }

  function getState(done) {
    root.get("/v1/state", function(ok, status, data, error) {
      if (ok && data) {
        root.revision = Number(data.revision || 0)
        root.sharedState = data.state || {}
        root.stateChanged()
      }
      if (done) done(ok, status, data, error)
    })
  }

  function putState(revision, state, requestId, done) {
    root.put("/v1/state", {
      revision: revision,
      state: state || {},
      request_id: requestId || root.requestId("state")
    }, function(ok, status, data, error) {
      if (ok && data) {
        root.revision = Number(data.revision || 0)
        root.sharedState = data.state || {}
        root.stateChanged()
      }
      if (done) done(ok, status, data, error)
    })
  }

  function listSessions(limit, device, done) {
    var path = "/v1/sessions?limit=" + encodeURIComponent(String(limit || 200))
    if (device && device !== "local") path += "&device=" + encodeURIComponent(device)
    root.get(path, done)
  }

  function aggregateSessions(limit, done) {
    root.get("/v1/devices/sessions?limit=" + encodeURIComponent(String(limit || 200)), done)
  }

  function messages(sessionId, limit, order, device, done) {
    var path = "/v1/sessions/" + encodeURIComponent(sessionId) + "/messages?limit=" +
      encodeURIComponent(String(limit || 200)) + "&order=" + encodeURIComponent(order || "desc")
    if (device && device !== "local") path += "&device=" + encodeURIComponent(device)
    root.get(path, done)
  }

  function createSession(spec, done) {
    var body = {
      workspace: spec && spec.location ? spec.location : (spec && spec.workspace ? spec.workspace : ""),
      title: spec && spec.title ? spec.title : "",
      model: spec && spec.model ? spec.model : null,
      agent: spec && spec.agent ? spec.agent : null,
      device_id: spec && spec.deviceId ? spec.deviceId : "local",
      request_id: (spec && spec.request_id) || root.requestId("create"),
      permissions: spec && spec.permissions ? spec.permissions : []
    }
    root.post("/v1/sessions", body, function(ok, status, data, error) {
      if (done) done(ok, status, ok && data ? data.session_id : "", error)
    })
  }

  function continueSession(sessionId, text, files, device, done, requestId) {
    root.post("/v1/sessions/" + encodeURIComponent(sessionId) + "/continue", {
      session_id: sessionId,
      text: text || "",
      files: files || [],
      device_id: device || "local",
      request_id: requestId || root.requestId("continue")
    }, done)
  }

  function sessionAction(sessionId, action, payload, done) {
    // Permission IDs identify a pending prompt. They must never double as
    // operation IDs, even when two devices use the same permission ID.
    var body = Object.assign({}, payload)
    if (!body.requestId) body.requestId = root.requestId("action")
    root.post("/v1/sessions/" + encodeURIComponent(sessionId) + "/action/" + encodeURIComponent(action), body, done)
  }

  function catalog(kind, directory, device, done) {
    var path = "/v1/catalog/" + encodeURIComponent(kind)
    var query = []
    if (directory) query.push("directory=" + encodeURIComponent(directory))
    if (device && device !== "local") query.push("device=" + encodeURIComponent(device))
    if (query.length) path += "?" + query.join("&")
    root.get(path, done)
  }

  function serverInfo(device, done) {
    root.get("/v1/info" + (device && device !== "local" ? "?device=" + encodeURIComponent(device) : ""), done)
  }

  function loadCapabilities(done) {
    root.get("/v1/system/capabilities", function(ok, status, data, error) {
      if (ok && data) root.capabilities = data
      if (done) done(ok, status, data, error)
    })
  }

  function hasCapability(name) {
    var features = root.capabilities && root.capabilities.features instanceof Array
      ? root.capabilities.features : []
    return features.indexOf(name) >= 0
  }

  function createRun(spec, done) {
    root.post("/v1/runs", {
      goal: spec && spec.goal ? spec.goal : "",
      mode: spec && spec.mode ? spec.mode : "team",
      workspace: spec && spec.workspace ? spec.workspace : "",
      repository_root: "",
      base_head: "",
      base_tree: "",
      dirty_snapshot: "",
      roles: spec && spec.roles ? spec.roles : {},
      budget: spec && spec.budget ? spec.budget : 0,
      concurrency: spec && spec.concurrency ? spec.concurrency : 2,
      max_attempts: spec && spec.maxAttempts ? spec.maxAttempts : 2
    }, done)
  }

  function managerList(done) { root.get("/v1/manager", done) }

  function recordRunNote(runId, message, generation, requestId, done) {
    root.post("/v1/manager/" + encodeURIComponent(runId) + "/steer", {
      message: message, expected_generation: generation, request_id: requestId || root.requestId("note")
    }, done)
  }

  function listRuns(limit, done) {
    root.get("/v1/runs?limit=" + encodeURIComponent(String(limit || 100)), done)
  }

  function getRun(runId, done) {
    root.get("/v1/runs/" + encodeURIComponent(runId), done)
  }

  function startRunPlan(runId, done) {
    root.post("/v1/runs/" + encodeURIComponent(runId) + "/plan", {}, done)
  }

  function submitRunPlan(runId, text, done) {
    root.post("/v1/runs/" + encodeURIComponent(runId) + "/plan/submit", { text: text || "" }, done)
  }

  function approveRun(runId, revision, graphHash, generation, done) {
    root.post("/v1/runs/" + encodeURIComponent(runId) + "/approve", {
      revision: revision,
      graph_hash: graphHash,
      generation: generation
    }, done)
  }

  function runAction(runId, action, body, done) {
    root.post("/v1/runs/" + encodeURIComponent(runId) + "/" + action, body || {}, done)
  }

  function completeTask(runId, taskId, text, done) {
    root.post("/v1/runs/" + encodeURIComponent(runId) + "/tasks/" +
      encodeURIComponent(taskId) + "/complete", { text: text || "" }, done)
  }

  function retryTask(runId, taskId, done) {
    root.post("/v1/runs/" + encodeURIComponent(runId) + "/tasks/" +
      encodeURIComponent(taskId) + "/retry", {}, done)
  }

  function verifyTask(runId, taskId, verdict, done) {
    root.post("/v1/runs/" + encodeURIComponent(runId) + "/tasks/" +
      encodeURIComponent(taskId) + "/verify", { verdict: verdict || "" }, done)
  }

  function finishSynthesis(runId, text, done) {
    root.post("/v1/runs/" + encodeURIComponent(runId) + "/synthesis", { text: text || "" }, done)
  }

  function runEvents(runId, after, done) {
    root.get("/v1/runs/" + encodeURIComponent(runId) + "/events?after=" +
      encodeURIComponent(String(after || 0)), done)
  }

  function listRunChecks(runId, done) {
    root.get("/v1/runs/" + encodeURIComponent(runId) + "/checks", done)
  }

  function listRunArtifacts(runId, done) {
    root.get("/v1/runs/" + encodeURIComponent(runId) + "/artifacts", done)
  }

  function listRunWorktrees(runId, done) {
    root.get("/v1/runs/" + encodeURIComponent(runId) + "/worktrees", done)
  }

  function createReview(runId, done, requestId) {
    root.post("/v1/runs/" + encodeURIComponent(runId) + "/reviews", {
      request_id: requestId || root.requestId("review")
    }, done)
  }

  function listReviews(runId, done) {
    root.get("/v1/runs/" + encodeURIComponent(runId) + "/reviews", done)
  }

  function githubRepos(limit, done) {
    root.get("/v1/github/repos?limit=" + encodeURIComponent(limit || 100), done)
  }

  function githubClone(repo, done) {
    // Keep the palette's string shorthand. A retry can supply the original
    // request envelope, including its request_id and optional clone root.
    var body = typeof repo === "string" ? {repo: repo} : Object.assign({}, repo)
    if (!body.request_id) body.request_id = root.requestId("github-clone")
    root.post("/v1/github/clone", body, done)
  }

  function githubPublish(spec, done) {
    var body = Object.assign({}, spec)
    if (!body.request_id) body.request_id = root.requestId("github-publish")
    root.post("/v1/github/publish", body, done)
  }

  function gitStatus(workspace, done) {
    root.get("/v1/git/status?workspace=" + encodeURIComponent(workspace || ""), done)
  }

  function gitDiff(workspace, mode, done) {
    root.get("/v1/git/diff?workspace=" + encodeURIComponent(workspace || "") +
      "&mode=" + encodeURIComponent(mode || "working"), done)
  }

  function gitBranches(workspace, done) {
    root.get("/v1/git/branches?workspace=" + encodeURIComponent(workspace || ""), done)
  }

  function gitWorktrees(workspace, done) {
    root.get("/v1/git/worktrees?workspace=" + encodeURIComponent(workspace || ""), done)
  }

  function gitStage(spec, done) {
    var body = spec || {}
    if (!body.request_id) body.request_id = root.requestId("git-stage")
    root.post("/v1/git/stage", body, done)
  }

  function gitUnstage(spec, done) {
    var body = spec || {}
    if (!body.request_id) body.request_id = root.requestId("git-unstage")
    root.post("/v1/git/unstage", body, done)
  }

  function gitCommit(spec, done) {
    var body = spec || {}
    if (!body.request_id) body.request_id = root.requestId("git-commit")
    root.post("/v1/git/commit", body, done)
  }

  function gitSwitch(spec, done) {
    var body = spec || {}
    if (!body.request_id) body.request_id = root.requestId("git-switch")
    root.post("/v1/git/switch", body, done)
  }

  function gitPush(spec, done) {
    var body = spec || {}
    if (!body.request_id) body.request_id = root.requestId("git-push")
    root.post("/v1/git/push", body, done)
  }

  function gitPull(spec, done) {
    var body = spec || {}
    if (!body.request_id) body.request_id = root.requestId("git-pull")
    root.post("/v1/git/pull", body, done)
  }

  function gitWorktreeAdd(spec, done) {
    var body = spec || {}
    if (!body.request_id) body.request_id = root.requestId("git-wt-add")
    root.post("/v1/git/worktrees", body, done)
  }

  function gitWorktreeRemove(spec, done) {
    var body = spec || {}
    if (!body.request_id) body.request_id = root.requestId("git-wt-rm")
    root.request("DELETE", "/v1/git/worktrees", body, done)
  }

  function gitPrCreate(spec, done) {
    var body = spec || {}
    if (!body.request_id) body.request_id = root.requestId("git-pr-create")
    root.post("/v1/git/pr", body, done)
  }

  function gitPrEdit(spec, done) {
    var body = spec || {}
    if (!body.request_id) body.request_id = root.requestId("git-pr-edit")
    root.request("PATCH", "/v1/git/pr", body, done)
  }

  function getReview(reviewId, done) {
    root.get("/v1/reviews/" + encodeURIComponent(reviewId), done)
  }

  function reviewDiff(reviewId, done) {
    root.get("/v1/reviews/" + encodeURIComponent(reviewId) + "/diff", done)
  }

  function addReviewComment(reviewId, path, line, body, done, requestId) {
    root.post("/v1/reviews/" + encodeURIComponent(reviewId) + "/comments", {
      path: path,
      line: line || 0,
      body: body || "",
      request_id: requestId || root.requestId("comment")
    }, done)
  }

  function requestReviewFix(reviewId, commentId, done, requestId) {
    root.post("/v1/reviews/" + encodeURIComponent(reviewId) + "/comments/" +
      encodeURIComponent(commentId) + "/fix", {
        request_id: requestId || root.requestId("fix")
      }, done)
  }

  function setReviewStatus(reviewId, status, done, requestId) {
    root.post("/v1/reviews/" + encodeURIComponent(reviewId) + "/status", {
      status: status,
      request_id: requestId || root.requestId("review-status")
    }, done)
  }

  function applyReview(reviewId, treeHash, requestId, done) {
    root.post("/v1/reviews/" + encodeURIComponent(reviewId) + "/apply", {
      tree_hash: treeHash,
      request_id: requestId || root.requestId("apply")
    }, done)
  }

  function undoReview(reviewId, requestId, done) {
    root.post("/v1/reviews/" + encodeURIComponent(reviewId) + "/undo", {
      request_id: requestId || root.requestId("undo")
    }, done)
  }

  function declineReview(reviewId, requestId, done) {
    root.post("/v1/reviews/" + encodeURIComponent(reviewId) + "/decline", {
      request_id: requestId || root.requestId("decline")
    }, done)
  }

  function listAttention(includeResolved, done) {
    root.get("/v1/attention?include_resolved=" + (includeResolved ? "true" : "false"), done)
  }

  function attentionAction(id, action, payload, done) {
    root.post("/v1/attention/" + encodeURIComponent(id) + "/" + action, payload || {}, done)
  }

  function usage(done) {
    root.get("/v1/usage", done)
  }

  function refreshUsage(config, done) {
    root.post("/v1/usage/refresh", config ? { config: config } : {}, done)
  }

  function usageSources(done) {
    root.get("/v1/usage/sources", done)
  }

  function restartBackend(done) {
    root.post("/v1/system/backend/restart", {}, done)
  }

  function diagnostics(done) {
    root.get("/v1/diagnostics", done)
  }

  function automation(requestId, action, payload, done) {
    root.post("/v1/automation", {
      request_id: requestId || root.requestId("automation"),
      action: action,
      payload: payload || {}
    }, done)
  }

  function eventStreamUrl(types, device) {
    if (!root.ready || !device || !types.length) return ""
    var query = "?device=" + encodeURIComponent(device)
    for (var i = 0; i < types.length; i++) query += "&types=" + encodeURIComponent(types[i])
    return root.baseUrl + "/v1/events" + query
  }

  function eventCurlConfig() {
    if (!root.ready) return ""
    return "header = \"Authorization: Bearer " + root.token + "\"\n"
  }

  function disconnectDaemon(message) {
    root.connectionGeneration++
    root.ready = false
    root.baseUrl = ""
    root.token = ""
    root.protocol = 0
    root.capabilities = {}
    root.sharedState = {}
    root.revision = 0
    root.lastError = message
    root.connectionChanged()
  }

  function acceptRuntime(info) {
    if (!info || !Number.isInteger(info.port) || info.port < 1 || info.port > 65535 ||
        typeof info.token !== "string" || !/^[0-9a-f]{64}$/.test(info.token)) {
      root.disconnectDaemon("Invalid yylva runtime file")
      return
    }
    if (info.protocol !== root.supportedProtocol) {
      root.disconnectDaemon("This client requires yylva daemon protocol " + root.supportedProtocol)
      return
    }
    var base = "http://127.0.0.1:" + info.port
    if (root.ready && root.baseUrl === base && root.token === info.token) return
    if (root.ready) root.disconnectDaemon("Reconnecting to yylva daemon")
    root.protocol = info.protocol
    root.baseUrl = base
    root.token = info.token
    root.ready = true
    root.lastError = ""
    root.loadCapabilities()
    root.connectionChanged()
  }

  property FileView runtimeFile: FileView {
    path: root.runtimePath
    watchChanges: true
    printErrors: false
    onLoaded: {
      var info = null
      try { info = JSON.parse(text()) } catch (e) { info = null }
      root.acceptRuntime(info)
    }
    onLoadFailed: root.disconnectDaemon("yylva daemon is not running")
    onFileChanged: reload()
  }

  property Timer retryTimer: Timer {
    interval: 2000
    repeat: true
    running: true
    onTriggered: if (!root.ready) runtimeFile.reload()
  }
}
