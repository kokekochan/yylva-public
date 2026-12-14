import QtQuick
import QtTest
import "../../apps/desktop" as Desktop

Item {
  id: viewport
  width: 1100
  height: 680

  QtObject {
    id: fake
    property var requests: []
    property var writes: []

    function gitStatus(workspace, done) { requests.push({ workspace: workspace, done: done }) }
    function gitDiff(workspace, mode, done) { requests.push({ workspace: workspace, mode: mode, done: done }) }
    function gitStage(body, done) { writes.push({ body: body, done: done }) }
    function gitUnstage(body, done) { writes.push({ body: body, done: done }) }
  }

  Desktop.GitPanel {
    id: panel
    anchors.fill: parent
    visible: false
    client: fake
  }

  TestCase {
    name: "GitPanel"
    when: windowShown
    readonly property string path: "src/🐦.ts"

    function init() {
      panel.visible = false
      viewport.width = 1100
      panel.treeVisible = true
      panel.fileCollapsed = false
      fake.requests = []
      fake.writes = []
      panel.workspace = "/alpha"
      panel.diffMode = "working"
      panel.filterText = ""
      panel.collapsedFolders = Object.create(null)
      compare(fake.requests.length, 0)
      panel.visible = true
      compare(fake.requests.length, 1)
    }

    function status() {
      var req = fake.requests.shift()
      req.done(true, 200, { root: req.workspace, branch: "main", head: "head", index_hash: "index" })
      return fake.requests.shift()
    }

    function diff(req, paths, hash) {
      var files = paths.map(function(p) {
        return { path: p, status: "M", additions: 1, deletions: 1, is_binary: false, rows: [] }
      })
      req.done(true, 200, { root: req.workspace, mode: req.mode, head: "head", branch: "main",
                            diff: { tree_hash: hash || "index", files: files } })
    }

    function test_staleRequests() {
      var old = status()
      panel.workspace = "/beta"
      var stale = status()
      panel.diffMode = "staged"
      diff(status(), ["new"])
      diff(stale, ["wrong mode"])
      diff(old, ["wrong workspace"])
      compare(panel.selectedPath, "new")
      compare(panel.gitStatus.root, "/beta")
      verify(!panel.canStage && panel.canUnstage)
      panel.refresh()
      var hidden = status()
      panel.visible = false
      diff(hidden, ["hidden"])
      verify(!panel.canWrite)
      compare(panel.selectedPath, "")
      panel.workspace = "/gamma"
      compare(fake.requests.length, 0)
    }

    function test_snapshotAndSelection() {
      diff(status(), [path, "other"])
      verify(panel.canStage)
      panel.filterText = "other"
      panel.mutate("gitStage")
      compare(fake.writes.length, 0)
      panel.filterText = ""
      panel.toggleFolder("src")
      verify(!panel.canStage)
      panel.toggleFolder("src")
      panel.mutate("gitStage")
      panel.mutate("gitStage")
      compare(fake.writes.length, 1)
      var request = fake.writes[0]
      compare(request.body.paths, [path])
      compare(request.body.workspace, "/alpha")
      compare(request.body.expected_head, "head")
      compare(request.body.expected_index_hash, "index")
      request.done(true, 200, { detail: "staged" })
      diff(status(), ["other"])
      compare(panel.selectedPath, "")
      verify(!panel.canStage)
      panel.mutate("gitStage")
      compare(fake.writes.length, 1)
    }

    function test_lateMutationAndAmbiguousName() {
      diff(status(), [path])
      panel.mutate("gitStage")
      panel.workspace = "/beta"
      verify(!panel.canWrite)
      fake.writes[0].done(true, 200, { detail: "old result" })
      var req = status()
      compare(req.workspace, "/beta")
      diff(req, ["bad\ufffdname"])
      compare(panel.statusNotice, "")
      verify(!panel.canStage)
      panel.mutate("gitStage")
      compare(fake.writes.length, 1)
    }

    function test_failedRefresh() {
      diff(status(), [path])
      panel.refresh()
      verify(!panel.canWrite)
      diff(status(), [path], "stale")
      verify(!panel.canWrite)
      panel.refresh()
      status().done(false, 500, null, "diff error")
      compare(panel.statusNotice, "diff error")
      verify(!panel.canWrite)
      panel.refresh()
      fake.requests.shift().done(false, 500, null, "status error")
      compare(panel.statusNotice, "status error")
      verify(!panel.canWrite)
      panel.refresh()
      diff(status(), [])
      verify(!panel.canStage)
      compare(panel.activeFile(), null)
    }

    function test_scalarOffsets() {
      var rows = findChild(panel, "diffRows")
      var html = rows.formatRowHtml({ text: "🐦let <", spans: [{ start: 1, end: 4, kind: "keyword" }] })
      compare(html, "🐦<span style='color:#5eea8c'>let</span> &lt;")
    }

    function test_responsiveSplit() {
      diff(status(), ["a/".repeat(25) + "long".repeat(24) + ".tsx"])
      panel.statusNotice = "Very long notification ".repeat(20)
      var tree = findChild(panel, "changedFiles")
      var rows = findChild(panel, "diffRows")
      for (var w of [1100, 640, 420, 640]) {
        viewport.width = w
        waitForRendering(panel)
        for (var name of ["changedFiles", "toggleTree", "foldDiff", "closeGit", "diffRows"]) {
          var control = findChild(panel, name)
          verify(control.visible && control.width > 0 && control.height > 0)
          var edge = control.mapToItem(panel, control.width, control.height)
          verify(edge.x <= w && edge.y <= panel.height, name + " outside " + w)
        }
        var top = tree.mapToItem(rows, 0, 0)
        verify(w === 420 ? top.y >= rows.height : top.x >= rows.width)
      }
      var toggle = findChild(panel, "toggleTree")
      mouseClick(toggle)
      verify(!tree.visible)
      mouseClick(toggle)
      verify(tree.visible)
    }

    function test_indentAndLongLines() {
      var req = status()
      var files = [path, "other"].map(function(p) {
        return { path: p, status: "A", additions: 3, deletions: 0, is_binary: false,
                 rows: ["foo", "    foo", p === path ? "long ".repeat(80) : "end"].map(function(text) {
                   return { kind: "addition", text: text,
                            spans: [{ start: text.length - 3, end: text.length, kind: "string" }] }
                 }) }
      })
      req.done(true, 200, { root: req.workspace, mode: req.mode, head: "head", branch: "main",
                            diff: { tree_hash: "index", files: files } })
      var rows = findChild(panel, "diffRows")
      tryVerify(function() { return rows.itemAtIndex(1) && rows.contentWidth > rows.width })
      var first = findChild(rows.itemAtIndex(0), "sourceText")
      var second = findChild(rows.itemAtIndex(1), "sourceText")
      verify(second.implicitWidth > first.implicitWidth * 2)
      rows.contentX = 120
      panel.selectedPath = "other"
      tryCompare(rows, "contentX", 0)
      tryCompare(rows, "contentWidth", rows.width)
    }
  }
}
