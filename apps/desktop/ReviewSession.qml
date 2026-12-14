import QtQuick
import "ReviewData.js" as ReviewData

// The session holds one presentation snapshot, never a local copy of the
// daemon's state machine. Ignore callbacks for a different view or connection.
QtObject {
  id: root
  required property var client
  required property string reviewId
  required property string runId
  required property bool active
  readonly property bool connected: !!client && client.ready !== false
  readonly property int connectionGeneration: client?.connectionGeneration ?? 0
  readonly property bool ready: active && connected && !!review && !!diff
  readonly property bool busy: phase !== ""
  readonly property string checkSummary: {
    if (checkState !== "ready") return checkState
    if (!checks.length) return "No checks for this tree"
    return checks.filter(c => c.status === "passed").length + "/" + checks.length + " checks passed"
  }

  property var review: null
  property var diff: null
  property var checks: []
  property string checkState: ""
  property string phase: ""
  property string errorText: ""
  property var retry: null
  property int generation: 0
  property bool initialized: false
  signal invalidated()
  signal inspected()
  signal changed()

  function invalidate(reason) {
    generation++
    review = null
    diff = null
    checks = []
    checkState = ""
    phase = ""
    errorText = reason || ""
    invalidated()
  }

  function reset() {
    if (!initialized) return
    invalidate()
    // The host can switch run, review and visibility in the same event.
    Qt.callLater(load)
  }

  function refresh() {
    if (busy) return
    invalidate()
    load()
  }

  function load() {
    if (!active || busy || ready) return
    if (!connected || !ReviewData.validId(reviewId)) {
      errorText = !connected ? "Daemon disconnected" : "Choose a review from a run"
      return
    }
    var ticket = ++generation
    phase = "Loading review…"
    client.getReview(reviewId, function(ok, status, data, error) {
      if (ticket !== generation) return
      if (!ok || !ReviewData.validReview(data, reviewId, runId)) {
        invalidate(error || "Unexpected review or run. Return to the run and refresh.")
        return
      }
      client.reviewDiff(reviewId, function(ok, status, artifact, error) {
        if (ticket !== generation) return
        if (!ok || !ReviewData.validDiff(artifact, data.tree_hash)) {
          invalidate(error || "Missing or mismatched diff. Press F5 to refresh.")
          return
        }
        review = data
        diff = artifact
        phase = ""
        inspected()
        loadChecks(ticket, data)
      })
    })
  }

  function loadChecks(ticket, data) {
    checkState = "Checks unavailable"
    if (typeof client.listRunChecks !== "function") return
    checkState = "Loading checks…"
    client.listRunChecks(data.run_id, function(ok, status, result) {
      if (ticket !== generation) return
      if (!ok || !Array.isArray(result?.checks)) {
        checkState = "Checks unavailable"
        return
      }
      checks = result.checks.filter(c => c && c.run_id === data.run_id && c.tree_hash === data.tree_hash)
      checkState = "ready"
    })
  }

  function can(decision) {
    return ready && !busy && ReviewData.available(review.status, decision)
  }

  function submit(decision, target) {
    if (!can(decision)) return
    if (decision === "comment" && (!target?.path || !target.body?.trim()
        || !diff.files.some(f => f.path === target.path))) return
    var ticket = generation
    phase = "Checking the displayed patch…"
    errorText = ""
    // Re-fetch the artifact *before* checking the latest review. Even a
    // change to just the comments invalidates an outstanding confirmation.
    client.reviewDiff(reviewId, function(ok, status, artifact, error) {
      if (ticket !== generation) return
      if (!ok || JSON.stringify(artifact) !== JSON.stringify(diff)) {
        invalidate(error || "Patch changed. Press F5 and inspect the new diff before deciding.")
        return
      }
      client.getReview(reviewId, function(ok, status, latest, error) {
        if (ticket !== generation) return
        if (!ok || JSON.stringify(latest) !== JSON.stringify(review)) {
          invalidate(error || "Review changed. Press F5 and inspect it again before deciding.")
          return
        }
        dispatch(ticket, decision, target)
      })
    })
  }

  function dispatch(ticket, decision, target) {
    // A lost response keeps its original ID, even across a refresh or a
    // daemon reconnect. Never submit automatically on startup or retry.
    var key = JSON.stringify([reviewId, review.run_id, review.tree_hash, review.status,
                              review.updated_at, decision, target])
    if (!retry || retry.key !== key)
      retry = { key: key, id: client.requestId("review-" + decision) }
    var request = retry
    phase = "Waiting for confirmation from the daemon…"
    function done(ok, status, reply, error) {
      if (ticket !== generation || request !== retry) return
      phase = ""
      if (!ok) {
        errorText = error || "No confirmed reply. Inspect the result before retrying."
        return
      }
      if (!ReviewData.validReceipt(review, decision, target, reply)) {
        invalidate("Unexpected review result. Press F5 and inspect the review before continuing.")
        return
      }
      retry = null
      // An idempotent retry may replay an old receipt. Read current state
      // separately rather than painting the receipt as current.
      invalidate()
      changed()
      Qt.callLater(load)
    }
    switch (decision) {
      case "approve":
      case "request":
        client.setReviewStatus(reviewId, ReviewData.statusFor(decision), done, request.id)
        break
      case "apply": client.applyReview(reviewId, review.tree_hash, request.id, done); break
      case "undo": client.undoReview(reviewId, request.id, done); break
      case "decline": client.declineReview(reviewId, request.id, done); break
      case "comment":
        client.addReviewComment(reviewId, target.path, target.line, target.body, done, request.id)
        break
    }
  }

  onClientChanged: { retry = null; reset() }
  onConnectedChanged: reset()
  onConnectionGenerationChanged: reset()
  onReviewIdChanged: reset()
  onRunIdChanged: reset()
  onActiveChanged: reset()
  Component.onCompleted: {
    initialized = true
    load()
  }
}
