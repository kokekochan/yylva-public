import QtQuick
import QtTest
import "plugins/yylva/shared" as Shared

DesktopStage {
  id: stage
  // Filled from the test daemon's private scratch directory by qt-daemon.sh.
  readonly property var fixtureRuntime: null
  Shared.YylvaClient { id: wire }

  TestCase {
    name: "DesktopDaemon"
    when: windowShown
    property var workspace
    property var review
    function initTestCase() {
      stage.start(this)
      workspace = findChild(stage.app, "workspaceView")
      review = findChild(stage.app, "reviewView")
      verify(!!workspace && !!review && !!stage.fixtureRuntime)
      stage.panel.notificationsEnabled = false
      stage.panel.workspaceDirectory = stage.fixtureRuntime.project
      // Only connect the two views under test. Other integrations stay offline.
      workspace.client = wire
      review.client = wire
      wire.acceptRuntime(stage.fixtureRuntime)
      verify(wire.ready)
    }

    function workingDiff() {
      let result = null
      wire.gitDiff(stage.fixtureRuntime.project, "working", (ok, code, data) => {
        result = { ok: ok, files: data?.diff?.files }
      })
      tryVerify(() => !!result)
      verify(result.ok && Array.isArray(result.files))
      return result.files
    }
    function decision(key, modifiers, action, status) {
      keyClick(key, modifiers)
      tryCompare(review, "pending", action)
      keyClick(Qt.Key_Return, Qt.ControlModifier)
      tryVerify(() => !!review.errorText || (review.ready && !review.busy && review.review.status === status))
      compare(review.errorText, "")
      compare(review.review.status, status)
    }
    function test_planThroughUndo() {
      const snapshot = workspace.snapshot
      tryVerify(() => workspace.inbox.current?.id === stage.fixtureRuntime.run, 10000)
      workspace.focusFirst()
      keyClick(Qt.Key_Return)
      tryCompare(stage.panel, "managerView", "run")
      tryVerify(() => snapshot.canApprove && !snapshot.loading)
      compare(snapshot.run.id, stage.fixtureRuntime.run)
      compare(snapshot.missing, [])
      keyClick(Qt.Key_4, Qt.AltModifier)
      keyClick(Qt.Key_A, Qt.AltModifier)
      tryVerify(() => !!snapshot.pending)
      compare(snapshot.pending.id, stage.fixtureRuntime.run)
      keyClick(Qt.Key_Return, Qt.ControlModifier)
      tryVerify(() => snapshot.terminal && !snapshot.loading, 30000)
      compare(snapshot.run.status, "done")
      compare(snapshot.missing, [])
      verify(snapshot.events.length > 0)
      compare(snapshot.run.tasks[0].status, "done")
      if (snapshot.review) {
        keyClick(Qt.Key_R, Qt.AltModifier)
      } else {
        keyClick(Qt.Key_C, Qt.AltModifier)
        tryVerify(() => snapshot.pending?.action === "review")
        keyClick(Qt.Key_Return, Qt.ControlModifier)
      }
      tryCompare(stage.panel, "managerView", "review")
      tryVerify(() => review.ready || !!review.errorText)
      compare(review.errorText, "")
      compare(review.review.run_id, stage.fixtureRuntime.run)
      compare(review.review.status, "open")
      const tree = review.review.tree_hash
      decision(Qt.Key_A, Qt.AltModifier, "approve", "approved")
      compare(workingDiff(), [])
      decision(Qt.Key_A, Qt.ControlModifier | Qt.AltModifier, "apply", "applied")
      const files = workingDiff()
      compare(files.length, 1)
      compare(files[0].path, "proof.txt")
      verify(files[0].patch.includes("-before\n+after"))
      decision(Qt.Key_U, Qt.ControlModifier | Qt.AltModifier, "undo", "approved")
      compare(review.review.tree_hash, tree)
      compare(workingDiff(), [])
      keyClick(Qt.Key_Backspace, Qt.AltModifier)
      tryCompare(stage.panel, "managerView", "run")
      tryVerify(() => snapshot.review?.tree_hash === tree && !snapshot.loading)
      compare(snapshot.missing, [])
    }
  }
}
