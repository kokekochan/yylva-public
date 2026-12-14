import QtQuick
import QtTest
import "plugins/yylva/Commands.js" as Commands

DesktopStage {
  id: stage
  WorkspaceFixture { id: fixture }
  TestCase {
    id: suite
    name: "DesktopProduct"
    when: windowShown
    property var workspace
    property var review
    function initTestCase() {
      stage.start(this)
      workspace = findChild(stage.app, "workspaceView")
      review = findChild(stage.app, "reviewView")
      verify(!!workspace && !!review)
      workspace.client = fixture
      stage.panel.workspaceDirectory = fixture.project
      stage.panel.notificationsEnabled = false
    }
    function init() {
      stage.panel.showInbox()
      workspace.allRuns(false)
      workspace.inbox.project = ""
      workspace.inbox.filter = ""
      tryCompare(workspace.inbox, "count", 2)
      workspace.inbox.focusRun("run-184")
      tryVerify(() => workspace.inbox.current?.id === "run-184")
    }
    function cleanup() {
      compare(fixture.writes, 0)
      stage.panel.paletteOpen = false
      stage.app.width = 1280
      stage.panel.showInbox()
    }
    function shot(name, data) {
      // Wait out the hover transition to capture the resting style.
      wait(120)
      stage.capture(suite, name + "-" + data.tag)
    }
    function test_responsiveInbox_data() {
      return [360,420,719,750,752,920,929,1024,1083,1084,1120,1280,1440,1920]
        .map(w => ({tag:w.toString(),width:w}))
    }
    function test_responsiveInbox(data) {
      stage.app.width = data.width
      tryCompare(workspace,"width",data.width - 4)
      const list = findChild(workspace, "runListPane")
      const summary = findChild(workspace, "runSummary")
      const rail = findChild(workspace, "workspaceRail")
      function assertPanes() {
        // Qt Quick defers RowLayout geometry until the next polish pass.
        // Wait for that pass, including after a preview swaps out the list.
        verify(waitForPolish(list.parent))
        let start = 0
        for (const pane of [rail, list, summary, findChild(workspace,"runDetail")]) {
          if (!pane.visible) continue
          verify(pane.x >= start, pane.objectName + " overlaps the previous pane at " + pane.x + " < " + start)
          verify(pane.width >= (pane === rail ? 160 : 210), pane.objectName + " is too small")
          start = pane.x + pane.width
          verify(start <= workspace.width, pane.objectName + " extends beyond the window")
        }
        verify(start >= workspace.width - 16,
          workspace.appRoot.managerView + " unused width " + (workspace.width - start))
      }
      tryCompare(list, "visible", true)
      tryCompare(rail, "visible", workspace.wide)
      tryCompare(summary, "visible", !workspace.narrow)
      tryVerify(() => list.width >= 300)
      assertPanes()
      if (workspace.narrow) {
        keyClick(Qt.Key_P, Qt.AltModifier)
        tryCompare(summary, "visible", true)
        tryCompare(list, "visible", false)
        assertPanes()
        keyClick(Qt.Key_Escape)
        tryCompare(summary, "visible", false)
      }
      workspace.openRow(workspace.inbox.current)
      tryCompare(stage.panel,"managerView","run")
      assertPanes()
    }
    function test_exactPaletteShortcuts() {
      const panel = stage.panel
      const palette = panel.panelContent.palette
      const commands = Commands.all(panel)
      verify(commands.length > 100)
      for (const command of commands) {
        verify(!!command.shortcut, command.id)
        const matches = Commands.search(panel, ">" + command.id, "all")
        compare(matches.length, 1, command.id)
        compare(matches[0].id, command.id)
      }
      keyClick(Qt.Key_P, Qt.ControlModifier | Qt.ShiftModifier)
      tryCompare(panel, "paletteOpen", true)
      const search = findChild(palette, "commandSearch")
      tryCompare(search, "activeFocus", true)
      search.text = ">manager.cha"
      keyClick(Qt.Key_Return)
      compare(palette.items.length, 0)
      compare(panel.managerView, "inbox")
      search.text = ">manager.chat"
      keyClick(Qt.Key_Return)
      tryCompare(panel, "managerView", "chat")
      tryCompare(panel, "paletteOpen", false)
    }
    function test_commandsAndSidebar() {
      const rail = findChild(workspace, "workspaceRail")
      tryCompare(rail, "visible", true)
      keyClick(Qt.Key_B, Qt.ControlModifier)
      tryCompare(rail, "visible", false)
      keyClick(Qt.Key_B, Qt.ControlModifier)
      tryCompare(rail, "visible", true)
      stage.panel.runSlashCommand("/runs")
      tryCompare(workspace.inbox, "runsOnly", true)
      stage.panel.runSlashCommand("/inbox")
      tryCompare(workspace.inbox, "runsOnly", false)
      stage.panel.runSlashCommand("/runs run-181")
      tryCompare(stage.panel, "managerView", "run")
      compare(stage.panel.managerRunId, "run-181")
      stage.panel.runSlashCommand("/review rev-184")
      tryCompare(review,"ready",true)
      compare(review.review.run_id, "run-184")
      compare(stage.panel.reviewOrigin,"")
      stage.panel.runSlashCommand("/review run-184")
      tryCompare(review,"ready",true)
      compare(review.review.run_id, "run-184")
      compare(stage.panel.reviewOrigin, "run-184")
    }
    function test_navigation_data() { return stage.sizes }
    function test_navigation(data) {
      stage.app.width = data.width
      workspace.focusFirst()
      compare(workspace.inbox.groups["Needs me"], 2)
      compare(workspace.inbox.groups.Working, 3)
      compare(workspace.inbox.groups.Done, 2)
      shot("inbox", data)
      keyClick(Qt.Key_Return)
      tryCompare(stage.panel, "managerView", "run")
      tryVerify(() => workspace.snapshot.review?.id === "rev-184")
      compare(stage.panel.activeRun.id, "run-184")
      tryCompare(workspace.snapshot, "loading", false)
      shot("run", data)
      keyClick(Qt.Key_R, Qt.AltModifier)
      tryCompare(stage.panel, "managerView", "review")
      tryCompare(review, "ready", true)
      compare(review.review.id, "rev-184")
      shot("review", data)
      keyClick(Qt.Key_Backspace, Qt.AltModifier)
      tryCompare(stage.panel, "managerView", "run")
    }
    function test_confirmationEscapeAndPalette() {
      workspace.inbox.focusRun("run-181")
      workspace.openRow(workspace.inbox.current)
      tryVerify(() => workspace.snapshot.canApprove)
      keyClick(Qt.Key_4, Qt.AltModifier)
      keyClick(Qt.Key_A, Qt.AltModifier)
      tryVerify(() => !!workspace.snapshot.pending)
      compare(workspace.snapshot.pending.id, "run-181")
      keyClick(Qt.Key_Escape)
      tryCompare(workspace.snapshot, "pending", null)
      keyClick(Qt.Key_P, Qt.ControlModifier | Qt.ShiftModifier)
      tryCompare(stage.panel, "paletteOpen", true)
      const palette = stage.panel.panelContent.palette
      tryVerify(() => palette.items.some(a => a.id === "orchestrator.approve"))
      keyClick(Qt.Key_Escape)
      tryCompare(stage.panel,"paletteOpen",false)
    }
    function test_chat_data() { return stage.sizes }
    function test_chat(data) {
      stage.app.width = data.width
      stage.panel.resetChat()
      const panel = stage.panel
      panel.currentModel = {providerID:"openai", modelID:"astra", label:"Astra", variant:"medium",
                            effortVariants:[{id:"medium",label:"Medium"}]}
      panel.messageModel.append({who:"You",body:"What changed in the Inbox?",kind:"user",images:[]})
      panel.messageModel.append({who:"Agent",body:"Waiting runs appear first. Select a run and press Enter to inspect its timeline.",kind:"assistant",images:[]})
      panel.setInputText("Show me the numbered diff")
      tryCompare(panel,"managerView","chat")
      shot("chat", data)
      keyClick(Qt.Key_1, Qt.ControlModifier)
      tryCompare(panel,"managerView","inbox")
      keyClick(Qt.Key_2, Qt.ControlModifier)
      tryCompare(panel,"managerView","chat")
      compare(panel.panelContent.input.text, "Show me the numbered diff")
    }
  }
}
