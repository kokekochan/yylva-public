import QtQuick
import "RunRows.js" as Rows
import "ReviewData.js" as ReviewData

// Only the selected run is expanded. Requests from a previous selection
// cannot repaint a new one, even when a daemon response arrives out of order.
QtObject {
  id: root
  required property var client
  required property string runId
  required property bool active
  property bool detailed: false
  property var run: null
  property var reviews: []
  property var checks: []
  property var artifacts: []
  property var events: []
  property var diff: null
  property string diffId: ""
  property int epoch: 0
  property bool complete: false
  property bool loading: false
  property bool writing: false
  property string error: ""
  property string notice: ""
  property var missing: []
  property var pending: null
  property var retry: null
  readonly property bool connected: active && !!client && client.ready && Rows.validId(runId)
  readonly property bool available: connected && !!run && run.id === runId && !error && !writing && !pending
  readonly property var review: reviews.length ? reviews[0] : null
  readonly property bool terminal: ["failed", "cancelled", "done"].indexOf(run?.status) >= 0
  readonly property bool awaiting: run?.status === "awaiting_approval"
  readonly property bool canApprove: available && awaiting && !run.approved_revision
    && !!run.plan?.graph_hash && run.plan?.tasks?.length > 0 && run.mode !== "plan"
  signal loaded(var value)
  signal changed()
  signal refreshed()
  signal reviewCreated(string id)
  signal noteRecorded()

  function reset() {
    ++epoch
    loading = false
    writing = false
    pending = null
    // A disconnected or hidden view may have lost a successful response.
    // Keep the request ID for an explicit retry of that exact operation.
    run = null
    reviews = []
    checks = []
    events = []
    artifacts = []
    diff = null
    diffId = ""
    error = ""
    notice = ""
    missing = []
    if (connected) Qt.callLater(refresh)
  }

  function unavailable(key) {
    if (missing.indexOf(key) < 0) missing = missing.concat([key])
  }

  function refresh() {
    if (!connected || loading || pending || writing) return
    const seq = ++epoch, id = runId
    loading = true
    let outstanding = detailed ? 5 : 3
    function live() { return seq === root.epoch && id === root.runId && root.connected }
    function finish() {
      if (live() && --outstanding === 0) {
        root.loading = false
        root.refreshed()
      }
    }
    function success(key) { root.missing = root.missing.filter(k => k !== key) }
    function list(key, ok, data) {
      if (!live()) return
      const rows = data?.[key]
      if (!ok || !Array.isArray(rows) || rows.some(r => !r || r.run_id !== id ||
          !Rows.validId(r.id) || (key === "reviews" && !r.tree_hash))) {
        root[key] = []
        root.unavailable(key)
      } else {
        success(key)
        if (JSON.stringify(root[key]) !== JSON.stringify(rows)) root[key] = rows
      }
      finish()
    }
    function nextPage() {
      const cursor = root.events.length ? root.events[root.events.length - 1].sequence : 0
      root.client.runEvents(id, cursor, (ok, status, data) => {
        if (!live()) return
        const batch = data?.events
        if (!ok || !Array.isArray(batch) || batch.some((e, i) => !e ||
            !Number.isSafeInteger(e.sequence) || e.sequence <= (i ? batch[i-1].sequence : cursor))) {
          root.unavailable("timeline")
        } else {
          success("timeline")
          if (batch.length) root.events = root.events.concat(batch).slice(-500)
          if (batch.length === 500) {
            Qt.callLater(function() { if (live()) nextPage() })
            return
          }
        }
        finish()
      })
    }
    client.getRun(id, (ok, status, data, message) => {
      if (!live()) return
      if (!ok || !data || data.id !== id || !Array.isArray(data.tasks)
          || !Number.isSafeInteger(data.revision) || !Number.isSafeInteger(data.generation)
          || (root.run && root.run.revision > data.revision)) {
        root.error = message || "Run changed or unavailable. Refresh to try again."
        root.run = null
      } else {
        root.error = ""
        if (JSON.stringify(root.run) !== JSON.stringify(data)) root.run = data
        root.loaded(data)
      }
      finish()
    })
    client.listRunChecks(id, (ok, status, data) => list("checks", ok, data))
    client.listReviews(id, (ok, status, data) => {
      if (!live()) return
      ++outstanding
      list("reviews", ok, data)
      const rev = root.review
      if (!rev || root.diffId !== rev.id || root.diff?.tree_hash !== rev.tree_hash) {
        root.diff = null
        root.diffId = ""
      }
      if (!rev || root.diff) {
        success("diff")
        finish()
        return
      }
      root.client.reviewDiff(rev.id, (valid, code, patch) => {
        if (!live()) return
        if (valid && ReviewData.validDiff(patch, rev.tree_hash)) {
          root.diff = patch
          root.diffId = rev.id
          success("diff")
        } else root.unavailable("diff")
        finish()
      })
    })
    if (detailed) {
      client.listRunArtifacts(id, (ok, status, data) => list("artifacts", ok, data))
      nextPage()
    }
  }

  function ask(action, title, payload) {
    if (!available || !detailed || (action === "approve" && !canApprove)) return
    ++epoch
    loading = false
    pending = { id: runId, action: action, title: title, payload: payload || "", snapshot: JSON.stringify(run) }
  }

  function confirm() {
    if (!pending || writing || !connected || runId !== pending.id) return
    const choice = pending, id = runId, seq = ++epoch
    pending = null
    writing = true
    notice = ""
    function live() { return root.epoch === seq && root.runId === id && root.connected }
    function finish(ok, status, data, message) {
      if (!live()) return
      root.writing = false
      if (!ok || !data) {
        root.notice = message || "Action failed. Refresh to check the run."
        root.refresh()
        return
      }
      root.retry = null
      if (choice.action === "note" && data.ok && data.run_id === id) {
        root.notice = "Note recorded in history only."
        root.noteRecorded()
      } else if (choice.action === "review" && data.run_id === id && Rows.validId(data.id)) {
        root.reviewCreated(data.id)
      } else if (data.id !== id) {
        root.notice = "Unexpected response. Refresh to check the run."
      }
      root.changed()
      root.refresh()
    }
    // Re-read the exact plan including file scope and acceptance criteria.
    // The daemon performs the authoritative revision and graph validation.
    client.getRun(id, (ok, status, current) => {
      if (!live()) return
      if (!ok || !current || JSON.stringify(current) !== choice.snapshot) {
        root.writing = false
        root.notice = "Run changed. Inspect it again before confirming."
        root.refresh()
        return
      }
      const action = choice.action
      if (action === "approve") {
        root.client.approveRun(id, current.revision, current.plan.graph_hash, current.generation, finish)
      } else if (action === "note" || action === "review") {
        const key = JSON.stringify([action, id, current.generation, choice.payload])
        if (root.retry?.key !== key) root.retry = { key: key, id: root.client.requestId(action) }
        if (action === "review") root.client.createReview(id, finish, root.retry.id)
        else root.client.recordRunNote(id, choice.payload, current.generation, root.retry.id, finish)
      } else if (action === "retry") {
        root.client.retryTask(id, choice.payload, finish)
      } else if (["pause", "resume", "cancel"].indexOf(action) !== -1) {
        root.client.runAction(id, action, {}, finish)
      } else finish(false, 0, null, "Unknown action")
    })
  }

  Component.onCompleted: {
    complete = true
    if (connected) refresh()
  }
  onRunIdChanged: if (complete) reset()
  onDetailedChanged: if (complete) reset()
  onConnectedChanged: if (complete) reset()
  readonly property Connections clientSignals: Connections {
    target: root.client
    ignoreUnknownSignals: true
    function onConnectionGenerationChanged() { root.reset() }
  }
  readonly property Timer update: Timer {
    running: root.connected && !root.pending && !root.writing && !root.loading
    interval: root.detailed ? 4000 : 10000
    repeat: true
    onTriggered: root.refresh()
  }
}
