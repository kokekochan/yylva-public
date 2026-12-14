import QtQuick
import QtTest
import "plugins/yylva/Commands.js" as Commands

DesktopStage {
  id: stage
  WorkspaceFixture { id: fixture }
  TestCase {
    id: suite
    name: "WorkspaceNavigation"
    when: windowShown
    property var workspace
    property var header
    property var mark

    function initTestCase() {
      stage.start(this)
      workspace = findChild(stage.app, "workspaceView")
      header = findChild(stage.app, "workspaceHeader")
      mark = findChild(header, "newChatRune")
      verify(!!workspace && !!header && !!mark)
      workspace.client = fixture
      stage.panel.workspaceDirectory = fixture.project
      stage.panel.notificationsEnabled = false
    }
    function init() {
      const panel = stage.panel
      stage.app.width = 1280
      panel.currentDeviceId = "local"
      panel.resetChat()
      panel.composer.drafts = []
      panel.showInbox()
      workspace.allRuns(false)
      workspace.inbox.project = ""
      workspace.inbox.filter = ""
      tryCompare(workspace.inbox, "count", 2)
      tryCompare(header, "enabled", true)
      verify(waitForPolish(stage.app.Window.window))
    }
    function cleanup() {
      compare(fixture.writes, 0)
      stage.app.usageOpen = false
      stage.panel.paletteOpen = false
      stage.panel.orchestratorOpen = false
      stage.panel.showInbox()
    }

    function test_freshChat_data() {
      return ["inbox", "runs", "run", "review", "git", "chat"].map(tag => ({ tag }))
    }
    function test_freshChat(data) {
      const panel = stage.panel
      const input = panel.panelContent.input
      const action = findChild(header, "newChat")
      panel.openSession("previous")
      panel.messageModel.append({who:"You",body:"Previous conversation",kind:"user",images:[]})
      panel.setInputText("Draft from previous")
      if (data.tag === "inbox") panel.showInbox()
      if (data.tag === "runs") panel.panelContent.showRuns()
      if (data.tag === "run") panel.showRun("run-184")
      if (data.tag === "review") panel.showReview("rev-184", "run-184")
      if (data.tag === "git") panel.gitOpen = true
      verify(waitForPolish(stage.app.Window.window))
      verify(mark.visible && mark.enabled)
      compare(mark.color.toString(), panel.tokens.accent.toString())
      compare(action.Accessible.name, "New chat")
      const before = panel.requestSerial
      mouseClick(mark)
      tryCompare(panel, "managerView", "chat")
      verify(!panel.gitOpen)
      compare(panel.requestSerial, before + 1)
      compare(panel.messageModel.count, 0)
      compare(panel.sessionId, "")
      compare(input.text, "")
      tryCompare(input, "activeFocus", true)
      compare(findChild(header, "newAction").Accessible.name, "New run")
      const restore = findChild(stage.app, "restoreDraftButton")
      tryCompare(restore, "visible", true)
      verify(waitForPolish(stage.app.Window.window))
      mouseClick(restore)
      compare(panel.sessionId, "previous")
      compare(input.text, "Draft from previous")
      tryCompare(restore, "visible", false)
    }

    function test_keyboardNavigation() {
      const panel = stage.panel
      const action = findChild(header, "newChat")
      action.forceActiveFocus()
      keyClick(Qt.Key_Return)
      tryCompare(panel, "managerView", "chat")
      panel.setInputText("An unsent question")
      keyClick(Qt.Key_3, Qt.ControlModifier)
      tryCompare(panel, "gitOpen", true)
      keyClick(Qt.Key_1, Qt.ControlModifier)
      tryCompare(panel, "gitOpen", false)
      compare(panel.managerView, "inbox")
      keyClick(Qt.Key_2, Qt.ControlModifier)
      compare(panel.panelContent.input.text, "An unsent question")
      keyClick(Qt.Key_N, Qt.ControlModifier)
      tryCompare(panel.panelContent.input, "text", "")
      verify(Commands.all(panel).some(c => c.id === "manager.restoreDraft"))
      keyClick(Qt.Key_D, Qt.AltModifier | Qt.ShiftModifier)
      compare(panel.panelContent.input.text, "An unsent question")
      verify(!Commands.all(panel).some(c => c.id === "manager.restoreDraft"))
      mouseClick(findChild(header, "newAction"))
      tryCompare(panel, "orchestratorOpen", true)
      tryCompare(header, "enabled", false)
      keyClick(Qt.Key_N, Qt.ControlModifier)
      compare(panel.panelContent.input.text, "An unsent question")
    }

    function test_usagePage() {
      const panel = stage.panel
      const loader = findChild(stage.app, "usageLoader")
      const action = findChild(stage.app, "usageNewChat")
      panel.openSession("kept")
      panel.setInputText("Park this question")
      keyClick(Qt.Key_4, Qt.ControlModifier)
      tryCompare(loader, "status", Loader.Ready)
      tryVerify(() => !!loader.item.panelContent && loader.item.panelContent.activeFocus)
      verify(!mark.visible)
      verify(action.visible && action.enabled)
      compare(action.Accessible.name, "New chat")

      // The usage page owns its account editor, setup and command palette.
      // Navigation must leave them intact, even if they lose keyboard focus.
      const page = loader.item
      page.renaming = true
      verify(!action.enabled)
      page.renaming = false
      keyClick(Qt.Key_K, Qt.ControlModifier)
      tryCompare(page.panelContent, "commandsOpen", true)
      verify(!action.enabled)
      keyClick(Qt.Key_Escape)
      for (const stageName of ["name", "running"]) {
        page.accounts.addStage = stageName
        verify(!action.enabled)
        keyClick(Qt.Key_N, Qt.ControlModifier)
        verify(stage.app.usageOpen)
        compare(panel.sessionId, "kept")
        compare(panel.panelContent.input.text, "Park this question")
      }
      page.accounts.addStage = ""
      tryCompare(action, "enabled", true)
      verify(waitForPolish(stage.app.Window.window))
      mouseClick(findChild(action, "newChatRune"))
      tryCompare(stage.app, "usageOpen", false)
      tryCompare(panel.panelContent.input, "activeFocus", true)
      compare(panel.sessionId, "")
      compare(panel.panelContent.input.text, "")
      compare(panel.composer.restorableDraft.session, "kept")
      keyClick(Qt.Key_4, Qt.ControlModifier)
      tryCompare(loader, "status", Loader.Ready)
      tryCompare(action, "enabled", true)
      keyClick(Qt.Key_N, Qt.ControlModifier)
      tryCompare(stage.app, "usageOpen", false)
      tryCompare(panel.panelContent.input, "activeFocus", true)
    }

    function test_approvalProtectsNavigation() {
      workspace.inbox.focusRun("run-181")
      workspace.openRow(workspace.inbox.current)
      tryVerify(() => workspace.snapshot.canApprove)
      keyClick(Qt.Key_4, Qt.AltModifier)
      keyClick(Qt.Key_A, Qt.AltModifier)
      tryVerify(() => !!workspace.snapshot.pending)
      verify(!mark.enabled)
      keyClick(Qt.Key_N, Qt.ControlModifier)
      compare(stage.panel.managerView, "run")
      compare(workspace.snapshot.pending.id, "run-181")
      keyClick(Qt.Key_Escape)
      tryCompare(workspace.snapshot, "pending", null)
      tryCompare(header, "enabled", true)
    }

    function test_filtersAndTabs() {
      const runs = findChild(header, "runsTab")
      const inbox = findChild(header, "inboxTab")
      const projectList = findChild(workspace, "projectList")
      mouseClick(runs)
      tryCompare(runs, "selected", true)
      compare(workspace.inbox.runsOnly, true)
      mouseClick(inbox)
      tryCompare(inbox, "selected", true)
      compare(workspace.inbox.runsOnly, false)
      verify(Commands.all(stage.panel).some(c => c.id === "manager.projects"))
      keyClick(Qt.Key_P, Qt.AltModifier | Qt.ShiftModifier)
      tryCompare(projectList, "activeFocus", true)
      keyClick(Qt.Key_Down)
      keyClick(Qt.Key_Return)
      tryCompare(workspace.inbox, "project", workspace.inbox.projects[0])
      verify(workspace.inbox.rows.every(row => row.run.workspace === workspace.inbox.project))
      keyClick(Qt.Key_F, Qt.ControlModifier)
      const search = findChild(workspace, "runFilter")
      tryCompare(search, "activeFocus", true)
      keyClick(Qt.Key_A)
      tryCompare(workspace.inbox, "filter", "a")
      keyClick(Qt.Key_F, Qt.AltModifier | Qt.ShiftModifier)
      tryCompare(workspace.inbox, "project", "")
      compare(workspace.inbox.filter, "")
      compare(search.text, "")
      compare(workspace.inbox.rows.length, 7)
    }

    function test_navigationFits_data() {
      return [360, 387, 388, 420, 485, 486, 583, 584, 623, 624, 723, 724, 955, 956, 1084, 1280]
        .map(width => ({ tag: String(width), width }))
    }
    function test_navigationFits(data) {
      stage.app.width = data.width
      tryCompare(header, "width", data.width - 4)
      verify(waitForPolish(stage.app.Window.window))
      let last = 0
      for (const id of ["newChat", "inboxTab", "runsTab", "chatTab", "historyTab",
          "changesTab", "agentsTab", "openCommands", "newAction"]) {
        const button = findChild(header, id)
        if (!button.visible) continue
        const start = button.mapToItem(header, 0, 0).x
        verify(start >= last, id + " overlaps another control")
        last = start + button.width
        verify(last <= header.width, id + " extends beyond the header")
        verify(!button.contentItem.truncated, id + " is truncated")
      }
      if (data.width === 360) {
        stage.panel.currentDeviceId = "A device with a name that will not fit"
        stage.panel.setInputText("Example")
        mouseClick(mark)
        const restore = findChild(stage.app, "restoreDraftButton")
        tryCompare(restore, "visible", true)
        verify(waitForPolish(stage.app.Window.window))
        verify(restore.mapToItem(stage.app, restore.width, 0).x <= data.width)
        verify(!restore.contentItem.truncated)
        stage.capture(suite, "restore-compact")
      }
    }
  }
}
