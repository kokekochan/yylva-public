import QtQuick
import QtTest

DesktopStage {
  id: stage
  TestCase {
    name: "ChatWelcome"
    when: windowShown
    property var welcome

    function initTestCase() {
      stage.start(this)
      welcome = findChild(stage.app, "chatWelcome")
      verify(!!welcome)
    }

    function init() {
      stage.app.width = 1280
      stage.app.height = 800
      const panel = stage.panel
      panel.currentDeviceId = "local"
      panel.workspaceDirectory = panel.paths.home
      panel.resetChat()
      panel.allSessions = []
      panel.sessionDevices = {}
      panel.notificationsEnabled = false
      tryCompare(welcome, "visible", true)
      tryCompare(panel.panelContent.input, "activeFocus", true)
    }

    function test_homeAndPlanning_data() {
      return stage.sizes.concat([{ tag: "compact", width: 360, height: 480 }])
    }
    function test_homeAndPlanning(data) {
      stage.app.width = data.width
      stage.app.height = data.height || 800
      const panel = stage.panel
      const question = findChild(welcome, "chatQuestion")
      const setup = findChild(welcome, "welcomeSetup")
      const plan = findChild(welcome, "welcomePlan")
      compare(question.text, "What repo are we working in today?")
      compare(setup.text, "Set up chat")
      verify(setup.visible && !plan.visible)
      panel.allSessions = [
        { id:"earlier", _deviceId:"local", location:{directory:"/projects/Northstar"}, time:{updated:1} },
        { id:"latest", _deviceId:"local", workspace:"/projects/Atlas", updated_at:3 },
        { id:"same", _deviceId:"local", workspace:"/projects/Atlas/.", updated_at:2 }
      ]
      compare(welcome.recent, ["/projects/Atlas", "/projects/Northstar"])
      const first = findChild(welcome, "recentProject0")
      tryVerify(() => first.visible && first.width > 0)
      stage.capture(this, "welcome-" + data.tag)
      verify(welcome.height <= welcome.parent.height)
      const draft = "Make the search faster"
      panel.setInputText(draft)
      mouseClick(first)
      tryCompare(panel, "workspaceDirectory", "/projects/Atlas")
      tryCompare(panel.panelContent.input, "activeFocus", true)
      verify(plan.visible && question.text.includes("Atlas"))
      stage.capture(this, "welcome-project-" + data.tag)
      verify(plan.mapToItem(welcome, 0, 0).x >= 0)
      verify(setup.mapToItem(welcome, setup.width, 0).x <= welcome.width)
      mouseClick(plan)
      tryCompare(panel, "orchestratorOpen", true)
      compare(panel.orchestratorMode, "plan")
      const goal = findChild(stage.app, "goalInput")
      tryCompare(goal, "activeFocus", true)
      compare(goal.text, "")
      compare(panel.messageModel.count, 0)
      compare(panel.creatingRun, false)
      keyClick(Qt.Key_Escape)
      tryCompare(panel, "orchestratorOpen", false)
      compare(panel.panelContent.input.text, draft)
      compare(panel.sessionId, "")
    }

    function test_recentProjectsRespectDeviceAndSessionBoundaries() {
      const panel = stage.panel
      panel.sessionDevices = { moved:"elsewhere" }
      panel.allSessions = [
        { id:"unknown", workspace:"/missing/owner" },
        { id:"moved", _deviceId:"local", workspace:"/stale" },
        { id:"conflict", _deviceId:"local", device_id:"north", workspace:"/conflict" },
        { id:"home", _deviceId:"local", workspace:panel.paths.home + "/." },
        { id:"invalid", _deviceId:"local", workspace:"/bad\ntext" },
        { id:"relative", _deviceId:"local", workspace:"../../private" },
        { id:"other", _deviceId:"north", workspace:"/remote/first" },
        { id:"offline", _deviceId:"north", _deviceOnline:false, workspace:"/remote/stale" },
        { id:"nested", _deviceId:"local", parentID:"root", workspace:"/child" },
        { id:"valid", _deviceId:"local", workspace:"/local/project" }
      ]
      compare(welcome.recent, ["/local/project"])
      panel.currentDeviceId = "north"
      compare(welcome.recent, ["/remote/first"])
      compare(panel.workspaceDirectory, panel.paths.home)
      panel.sessionId = "active"
      verify(!welcome.visible)
      panel.sessionId = ""
      panel.busy = true
      verify(!welcome.visible)
      panel.busy = false
      panel.messageModel.append({who:"You",body:"Hello",kind:"user",images:[]})
      verify(!welcome.visible)
    }

    function test_pathPickerKeepsDraftAndRejectsChangedDevice() {
      const panel = stage.panel
      const palette = panel.panelContent.palette
      const argument = findChild(palette, "commandArgument")
      const choose = findChild(welcome, "welcomeWorkspace")
      panel.setInputText("My unsent draft")
      mouseClick(choose)
      tryCompare(argument, "activeFocus", true)
      compare(palette.argumentFor.id, "preset.workspace")
      argument.text = "/projects/wrong-device"
      panel.currentDeviceId = "west"
      keyClick(Qt.Key_Return)
      compare(panel.workspaceDirectory, panel.paths.home)
      compare(palette.argumentFor, null)
      panel.paletteOpen = false
      panel.currentDeviceId = "local"
      mouseClick(choose)
      tryCompare(argument, "activeFocus", true)
      argument.text = "/projects/Two words"
      keyClick(Qt.Key_Return)
      tryCompare(panel, "workspaceDirectory", "/projects/Two words")
      compare(panel.panelContent.input.text, "My unsent draft")
      compare(panel.messageModel.count, 0)
    }
  }
}
