import QtQuick
import QtTest
import "../../apps/desktop" as Desktop

TestCase {
  name: "ChatScope"
  Desktop.ChatScope {
    id: scope
    home: "/home/test"
    workspace: home
    device: "local"
  }

  function init() {
    scope.device = "local"
    scope.workspace = scope.home
    scope.reset()
  }

  function test_localHomeIsAlwaysPlan() {
    for (let path of [scope.home, scope.home + "/", "/home//test/./"]) {
      scope.workspace = path
      scope.selectedAgent = "build"
      compare(scope.agent, "plan")
      compare(scope.blocked, "")
      verify(scope.selectAgent("build").includes("/workspace"))
      compare(scope.selectAgent("plan"), "")
      verify(scope.hint.includes("read-only Plan"))
    }
  }

  function test_remoteNeedsProject() {
    scope.device = "remote"
    verify(scope.blocked.includes("/workspace"))
    verify(scope.selectAgent("plan") !== "")
    compare(scope.device, "remote")
    scope.workspace = "/home/test/src"
    compare(scope.blocked, "")
    compare(scope.agent, "")
    compare(scope.selectAgent("build"), "")
    compare(scope.agent, "build")
    scope.device = "local"
    compare(scope.agent, "")
  }

  function test_projectChoiceCannotLeakIntoNewChats() {
    scope.workspace = scope.home + "-other"
    compare(scope.selectAgent("build"), "")
    compare(scope.agent, "build")
    scope.reset()
    compare(scope.agent, "")
    scope.selectAgent("build")
    scope.workspace = scope.home
    compare(scope.agent, "plan")
    scope.workspace = scope.home + "/src"
    compare(scope.agent, "")
    compare(scope.hint, "")
  }
}
