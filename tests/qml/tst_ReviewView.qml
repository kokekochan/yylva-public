import QtQuick
import QtTest
import "../../apps/desktop" as Desktop

Item {
  id: viewport
  width: 1080
  height: 620

  QtObject {
    id: fake
    property int connectionGeneration: 0
    property bool ready: true
    property int nextId: 0
    property var calls: []
    function requestId(s) { return s + "-" + (++nextId) }
    function getReview(id, done) { calls.push({ kind: "review", id, done }) }
    function reviewDiff(id, done) { calls.push({ kind: "diff", id, done }) }
    function listRunChecks(id, done) { calls.push({ kind: "checks", id, done }) }
    function setReviewStatus(id, value, done, key) { calls.push({ kind: "status", id, value, done, key }) }
    function applyReview(id, tree, key, done) { calls.push({ kind: "apply", id, tree, key, done }) }
    function undoReview(id, key, done) { calls.push({ kind: "undo", id, key, done }) }
    function declineReview(id, key, done) { calls.push({ kind: "decline", id, key, done }) }
    function addReviewComment(id, path, line, body, done, key) {
      calls.push({ kind: "comment", id, path, line, body, done, key })
    }
  }

  Desktop.ReviewView {
    id: panel
    anchors.fill: parent
    visible: false
    client: fake
    reviewId: "rev"
    runId: "run"
  }
  SignalSpy { id: changed; target: panel; signalName: "changed" }
  SignalSpy { id: exited; target: panel; signalName: "closeRequested" }

  TestCase {
    id: test
    name: "ReviewView"
    when: windowShown
    function init() {
      panel.visible = false
      viewport.width = 1080
      panel.reviewId = "rev"
      panel.runId = "run"
      panel.shortcutsEnabled = true
      fake.calls = []
      fake.ready = true
      changed.clear()
      exited.clear()
      panel.visible = true
    }

    function review(status) {
      return { id: panel.reviewId, run_id: "run", title: "Review: route waiting runs to the inbox",
               comments: [], tree_hash: "7ac81bf", status: status || "open", updated_at: 20 }
    }
    function diff() {
      return { tree_hash: "7ac81bf", files: [
        { path: "src/manager/inbox.ts", status: "M", additions: 2, deletions: 1, rows: [
            { text: "@@ -8,1 +8,2 @@", kind: "hunk" },
            { text: "    return run.blocked", old_line: 8, kind: "deletion" },
            { text: "    return run.state === 'awaiting_approval'", new_line: 8, kind: "addition" },
            { text: "      || run.state === 'review_ready'", new_line: 9, kind: "addition" }
          ] },
        { path: "README.md", status: "M", additions: 0, deletions: 0, patch: "old mode 644\nnew mode 755" }
      ] }
    }
    function checks() {
      return { checks: [
        { run_id: "run", tree_hash: "7ac81bf", command: "cargo test", status: "passed" },
        { run_id: "run", tree_hash: "other", command: "old", status: "failed" },
        { run_id: "other", tree_hash: "7ac81bf", command: "other", status: "passed" }
      ] }
    }

    function call(kind) {
      tryVerify(() => fake.calls.length > 0, 1000, "missing " + kind)
      var req = fake.calls.shift()
      compare(req.kind, kind)
      compare(req.id, kind === "checks" ? "run" : panel.reviewId)
      return req
    }
    function action(name) {
      var a = panel.actions.find(x => x.objectName === name)
      verify(!!a, name)
      return a
    }
    function attached(name) {
      var child = findChild(panel, name)
      verify(!!child, name)
      return child
    }
    function inspect(status) {
      call("review").done(true, 200, review(status))
      call("diff").done(true, 200, diff())
      call("checks").done(true, 200, checks())
      verify(panel.ready)
      verify(!panel.busy)
      waitForRendering(panel)
    }
    function submit(decision, status, endpoint) {
      action("review." + decision).trigger()
      compare(panel.pending, decision)
      compare(fake.calls.length, 0)
      action("patch.confirm").trigger()
      call("diff").done(true, 200, diff())
      call("review").done(true, 200, review(status))
      var req = call(endpoint)
      verify(!!req.key)
      verify(panel.busy)
      return req
    }

    function test_confirmApprovalApplyUndo() {
      inspect("open")
      verify(!action("review.apply").enabled)
      mouseClick(attached("reviewApprove"))
      compare(panel.pending, "approve")
      verify(attached("patchConsequence").text.includes("7ac81bf"))
      keyClick(Qt.Key_Escape)
      compare(panel.pending, "")
      compare(fake.calls.length, 0)
      var approval = submit("approve", "open", "status")
      compare(approval.value, "approved")
      approval.done(true, 200, review("approved"))
      compare(changed.count, 1)
      inspect("approved")
      var apply = submit("apply", "approved", "apply")
      compare(apply.tree, "7ac81bf")
      verify(apply.key !== approval.key)
      keyClick(Qt.Key_A, Qt.ControlModifier | Qt.AltModifier)
      compare(fake.calls.length, 0)
      apply.done(true, 200, { review: review("applied"), tree_hash: apply.tree })
      inspect("applied")
      verify(!action("review.approve").enabled)
      verify(!action("review.decline").enabled)
      var undo = submit("undo", "applied", "undo")
      verify(undo.key !== apply.key)
      undo.done(true, 200, { review: review("approved"), tree_hash: "7ac81bf" })
      inspect("approved")
      compare(changed.count, 3)
    }

    function test_changesAndDecline() {
      inspect("approved")
      var change = submit("request", "approved", "status")
      compare(change.value, "changes_requested")
      change.done(true, 200, review("changes_requested"))
      inspect("changes_requested")
      verify(!action("review.apply").enabled)
      submit("decline", "changes_requested", "decline").done(true, 200, { review: review("declined") })
      inspect("declined")
      for (var decision of ["apply", "undo", "decline", "approve", "request"])
        verify(!action("review." + decision).enabled)
    }

    function test_ambiguousRetryAndWrongReceipt() {
      inspect("approved")
      var initial = submit("apply", "approved", "apply")
      initial.done(false, 0, null, "Lost response")
      verify(panel.errorText.includes("Lost response"))
      action("review.refresh").trigger()
      inspect("approved")
      var retry = submit("apply", "approved", "apply")
      compare(retry.key, initial.key)
      retry.done(true, 200, { review: review("applied"), tree_hash: "wrong" })
      verify(!panel.ready)
      verify(panel.errorText.includes("Unexpected review result"))
      compare(changed.count, 0)
    }

    function test_validateSnapshot() {
      call("review").done(true, 200, Object.assign(review(), { run_id: "wrong" }))
      verify(!panel.ready)
      action("review.refresh").trigger()
      call("review").done(true, 200, review())
      call("diff").done(true, 200, Object.assign(diff(), { tree_hash: "wrong" }))
      verify(!panel.ready)
      action("review.refresh").trigger()
      call("review").done(true, 200, review())
      var patch = diff()
      patch.files.push(patch.files[0])
      call("diff").done(true, 200, patch)
      verify(!panel.ready)
      action("review.refresh").trigger()
      call("review").done(true, 200, review())
      call("diff").done(true, 200, { tree_hash: "7ac81bf", files: [{ path: "bad", rows: [] }] })
      verify(!panel.ready)
      verify(!action("review.approve").enabled)
      compare(fake.calls.length, 0)
    }

    function test_completeTreeAndRawEvidence() {
      call("review").done(true, 200, review())
      var patch = diff()
      patch.files.push({ path: "src/manager/icon.png", status: "A", is_binary: true })
      call("diff").done(true, 200, patch)
      call("checks").done(true, 200, checks())
      verify(panel.ready)
      waitForRendering(panel)
      var summary = attached("reviewSummary")
      verify(summary.text.includes("3 files  +2 −1"))
      var rows = attached("diffRows")
      var files = attached("fileRows")
      var ts = files.model.findIndex(r => r.key === "src/manager/inbox.ts")
      tryVerify(() => !!files.itemAtIndex(ts))
      compare(files.itemAtIndex(ts).language, "TS")
      compare(files.itemAtIndex(ts).status, "M")
      action("review.next").trigger()
      compare(rows.model, ["old mode 644", "new mode 755"])
      action("review.next").trigger()
      compare(rows.model, ["Binary file differs"])
      compare(rows.selectedLine, 0)
      action("review.filter").trigger()
      keyClick(Qt.Key_Q)
      compare(files.count, 0)
      verify(summary.text.includes("3 files  +2 −1"))
      panel.visible = false
      panel.visible = true
      inspect("open")
      verify(files.count > 0)
      compare(rows.file.path, "src/manager/inbox.ts")
    }

    function test_preflightRejectsChangedContentOrStatus() {
      inspect("approved")
      action("review.apply").trigger()
      action("patch.confirm").trigger()
      var patch = diff()
      patch.files[0].rows[2].text = "different"
      call("diff").done(true, 200, patch)
      verify(!panel.ready)
      compare(fake.calls.length, 0)
      action("review.refresh").trigger()
      inspect("approved")
      action("review.apply").trigger()
      action("patch.confirm").trigger()
      call("diff").done(true, 200, diff())
      call("review").done(true, 200, review("changes_requested"))
      verify(!panel.ready)
      compare(fake.calls.length, 0)
      compare(changed.count, 0)
    }

    function test_staleReadsAndWrites() {
      var stale = call("review")
      panel.reviewId = "second"
      inspect("approved")
      stale.done(true, 200, Object.assign(review(), { id: "rev" }))
      compare(panel.review.id, "second")
      action("review.apply").trigger()
      action("patch.confirm").trigger()
      var diffReq = call("diff")
      panel.visible = false
      diffReq.done(true, 200, diff())
      compare(fake.calls.length, 0)
      panel.visible = true
      inspect("approved")
      var post = submit("apply", "approved", "apply")
      fake.ready = false
      fake.connectionGeneration++
      verify(!panel.ready)
      fake.ready = true
      inspect("approved")
      post.done(true, 200, { review: review("applied"), tree_hash: "7ac81bf" })
      compare(changed.count, 0)
      compare(panel.review.status, "approved")
      compare(submit("apply", "approved", "apply").key, post.key)
    }

    function test_keyboardCommentAndChecks() {
      inspect("open")
      panel.shortcutsEnabled = false
      keyClick(Qt.Key_A, Qt.AltModifier)
      compare(panel.pending, "")
      panel.shortcutsEnabled = true
      keyClick(Qt.Key_K, Qt.AltModifier)
      compare(panel.tab, "checks")
      compare(attached("reviewDetails").count, 1)
      keyClick(Qt.Key_K, Qt.AltModifier)
      compare(panel.tab, "diff")
      attached("diffRows").currentIndex = 3
      keyClick(Qt.Key_C, Qt.AltModifier)
      compare(panel.tab, "comments")
      var editor = attached("reviewEditor")
      tryVerify(() => editor.activeFocus)
      editor.text = "  Keep completed runs out.  "
      keyClick(Qt.Key_Return, Qt.ControlModifier)
      call("diff").done(true, 200, diff())
      call("review").done(true, 200, review())
      var comment = call("comment")
      compare(comment.path, "src/manager/inbox.ts")
      compare(comment.line, 9)
      compare(comment.body, "Keep completed runs out.")
      verify(!!comment.key)
      comment.done(true, 200, { id: "note1", review_id: "rev", path: comment.path, line: 9, body: comment.body })
      compare(changed.count, 1)
      inspect("open")
      keyClick(Qt.Key_Backspace, Qt.AltModifier)
      compare(exited.count, 1)
    }

    function test_responsive() {
      inspect("open")
      for (var w of [1200, 740, 670, 420, 395, 350]) {
        viewport.width = w
        waitForRendering(panel)
        for (var name of ["reviewRequest", "reviewApprove", "reviewChecks", "reviewComments",
                           "changedFiles", "toggleTree", "foldDiff", "reviewBack", "diffRows"]) {
          var control = attached(name)
          verify(control.visible && control.width > 0 && control.height > 0, name)
          var edge = control.mapToItem(panel, control.width, control.height)
          verify(edge.x <= w && edge.y <= panel.height, name + " outside " + w)
        }
        var rows = attached("diffRows")
        var tree = attached("changedFiles")
        var top = tree.mapToItem(rows, 0, 0)
        verify(w < 560 ? top.y >= rows.height : top.x >= rows.width)
      }
    }
  }
}
