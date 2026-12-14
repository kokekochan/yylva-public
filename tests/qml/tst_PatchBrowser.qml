import QtQuick
import QtTest
import "../../apps/desktop" as Desktop

Item {
  width: 1060
  height: 640
  QtObject {
    id: fake
    property int connectionGeneration: 0
    property bool ready: true
    property var writes: []
    property string branch: "topic"
    property int counter: 0
    function gitStatus(path, done) {
      done(true, 200, { root: path, branch: branch, head: "head", index_hash: "index" })
    }
    function gitDiff(path, mode, done) {
      var rows = [
        { kind: "hunk", text: "@@ -8,1 +8,1 @@" },
        { kind: "deletion", old_line: 8, text: "    /* removed */" },
        { kind: "addition", new_line: 8, text: "    let x = " + "needle".repeat(90) },
        { kind: "hunk", text: "@@ -90,1 +90,1 @@" },
        { kind: "addition", new_line: 90, text: "    let y = value < 2" }
      ]
      var files = ["src/main.ts", "z.txt", "src/lib.qml", "__proto__/constructor"].map((p, i) => ({
        path: p, rows: i === 0 ? rows : [], status: "M", additions: 2, deletions: 1,
        patch: "old mode 100644\nnew mode 100755"
      }))
      done(true, 200, { root: path, mode: mode, head: "head", branch: branch,
        diff: { tree_hash: "index", files: files } })
    }
    function gitPush(body, done) {
      if (!body.request_id) body.request_id = "push-" + (++counter)
      writes.push({ body: body, done: done })
    }
  }

  Desktop.GitPanel {
    id: panel
    anchors.fill: parent
    visible: false
    client: fake
    workspace: "/sample"
  }

  TestCase {
    name: "PatchBrowser"
    when: windowShown
    function action(name) {
      var a = panel.actions.find(x => x.objectName === name)
      verify(!!a, name)
      return a
    }
    function init() {
      panel.visible = false
      fake.branch = "topic"
      fake.writes = []
      fake.ready = true
      panel.diffMode = "working"
      panel.treeVisible = true
      panel.fileCollapsed = false
      panel.collapsedFolders = Object.create(null)
      panel.filterText = ""
      panel.shortcutsEnabled = true
      panel.visible = true
      waitForRendering(panel)
      panel.focusFirst()
    }

    function test_filesAndFilter() {
      var files = findChild(panel, "fileRows")
      panel.toggleFolder("src")
      compare(panel.selectedFile, null)
      verify(!panel.canStage)
      keyClick(Qt.Key_F, Qt.ControlModifier)
      var field = findChild(panel, "fileFilter")
      verify(field.activeFocus)
      keyClick(Qt.Key_Q)
      compare(panel.treeRows.map(r => r.key), ["src", "src/lib.qml"])
      keyClick(Qt.Key_Return)
      compare(panel.selectedPath, "src/lib.qml")
      compare(findChild(panel, "diffRows").count, 2)
      action("git.filter").trigger()
      keyClick(Qt.Key_Backspace)
      compare(field.text, "")
      verify(!panel.canStage)
      keyClick(Qt.Key_Down)
      verify(files.activeFocus)
      files.currentIndex = 0
      keyClick(Qt.Key_Left)
      verify(panel.collapsedFolders["__proto__"])
      keyClick(Qt.Key_Right)
      verify(!panel.collapsedFolders["__proto__"])
      keyClick(Qt.Key_Down)
      keyClick(Qt.Key_Return)
      compare(panel.selectedPath, "__proto__/constructor")
      keyClick(Qt.Key_Down, Qt.AltModifier)
      compare(panel.selectedPath, "z.txt")
    }

    function test_hunksAndGutter() {
      var rows = findChild(panel, "diffRows")
      rows.currentIndex = 0
      keyClick(Qt.Key_Right, Qt.AltModifier)
      compare(rows.currentIndex, 3)
      keyClick(Qt.Key_Left, Qt.AltModifier)
      compare(rows.currentIndex, 0)
      rows.currentIndex = 2
      compare(rows.selectedLine, 8)
      tryVerify(() => rows.contentWidth > rows.width)
      keyClick(Qt.Key_Right)
      verify(rows.contentX > 0)
      var gutter = findChild(rows.itemAtIndex(2), "lineNumbers")
      compare(gutter.mapToItem(rows, 0, 0).x, 0)
      compare(rows.formatRowHtml({ text: "<img>&", spans: [{ start: 2, end: 1 }] }), "&lt;img&gt;&amp;")
      keyClick(Qt.Key_Z, Qt.AltModifier)
      verify(panel.fileCollapsed)
      action("git.fold").trigger()
      verify(!panel.fileCollapsed)
    }

    function test_shortcutsAndModal() {
      panel.shortcutsEnabled = false
      verify(action("git.push").enabled)
      keyClick(Qt.Key_P, Qt.ControlModifier | Qt.AltModifier)
      compare(panel.pending, "")
      panel.shortcutsEnabled = true
      keyClick(Qt.Key_P, Qt.ControlModifier | Qt.AltModifier)
      compare(panel.pending, "gitPush")
      compare(fake.writes.length, 0)
      keyClick(Qt.Key_T, Qt.AltModifier)
      verify(panel.treeVisible)
      keyClick(Qt.Key_Escape)
      compare(panel.pending, "")
      compare(fake.writes.length, 0)
      panel.visible = false
      keyClick(Qt.Key_T, Qt.AltModifier)
      verify(panel.treeVisible)
    }

    function test_pushChecksSnapshotAndRetry() {
      action("git.push").trigger()
      fake.branch = "different"
      action("patch.confirm").trigger()
      compare(fake.writes.length, 0)
      compare(panel.gitStatus.branch, "different")
      action("git.push").trigger()
      keyClick(Qt.Key_Return, Qt.ControlModifier)
      compare(fake.writes.length, 1)
      verify(!action("git.push").enabled)
      fake.writes[0].done(false, 0, null, "Lost response")
      action("git.push").trigger()
      action("patch.confirm").trigger()
      compare(fake.writes.length, 2)
      compare(fake.writes[1].body.request_id, fake.writes[0].body.request_id)
      fake.writes[1].done(true, 200, { detail: "pushed" })
      compare(panel.statusNotice, "pushed")
    }

    function test_reconnectInvalidatesOldWrite() {
      action("git.push").trigger()
      action("patch.confirm").trigger()
      verify(panel.writing)
      fake.ready = false
      fake.connectionGeneration++
      verify(!panel.canWrite)
      verify(!panel.writing)
      fake.ready = true
      tryVerify(() => !!panel.gitStatus)
      action("git.push").trigger()
      action("patch.confirm").trigger()
      compare(fake.writes.length, 2)
      fake.writes[0].done(true, 200, { detail: "stale" })
      verify(panel.writing)
      fake.writes[1].done(true, 200, { detail: "current" })
      compare(panel.statusNotice, "current")
    }
  }
}
