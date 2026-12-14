import QtQuick
import QtTest
import "../../apps/desktop" as Desktop
import "../../apps/desktop/ThemeTokens.js" as Tokens

Item {
  width: 420
  height: 800
  QtObject {
    id: host
    property var tokens: Tokens.yylvaGreen
    property var client: ({ capabilities: {} })
    property string currentDeviceId: "local"
    property string workspaceDirectory: "/project"
    property string orchestratorMode: "team"
    property string orchestratorGoal: "Keep selection on refresh"
    property int orchestratorConcurrency: 2
    property real orchestratorBudget: 6
    property string currentModelKey: "fixture/model"
    property var orchestratorRoles: ({ orchestrator: currentModelKey, executor: currentModelKey,
      verifier: currentModelKey, workers: [currentModelKey] })
    property var orchestratorModelChoices: [{ value: currentModelKey, label: "Model", route: "Fixture", display: "Model · Fixture" }]
    property bool creatingRun: false
    property string errorText: ""
    property var submissions: []
    function startOrchestratedRun(spec) { submissions = submissions.concat([spec]) }
  }
  Desktop.OrchestratorPanel {
    id: panel
    anchors.fill: parent
    panelRoot: host
    onCloseRequested: open = false
  }
  TestCase {
    name: "PlanQuestions"
    when: windowShown
    property var answer
    property var guide
    property var goal
    function initTestCase() {
      answer = findChild(panel, "planningAnswer")
      guide = findChild(panel, "planQuestions")
      goal = findChild(panel, "goalInput")
    }
    function init() {
      panel.open = false
      host.currentDeviceId = "local"
      host.workspaceDirectory = "/project"
      host.orchestratorMode = "team"
      host.orchestratorGoal = "Keep selection on refresh"
      host.submissions = []
      panel.open = true
      tryCompare(goal, "activeFocus", true)
      compare(guide.step, 0)
      compare(guide.details.length, 0)
    }
    function press(name) {
      const button = findChild(panel, name)
      tryVerify(() => button.visible && button.enabled && button.width > 0)
      verify(waitForPolish(panel.Window.window))
      mouseClick(button)
    }
    function test_optionalInEveryMode_data() {
      return ["plan","pair","team","boost"].map(value => ({ tag:value, mode:value }))
    }
    function test_optionalInEveryMode(data) {
      host.orchestratorMode = data.mode
      press("finishQuestions")
      verify(!guide.expanded)
      compare(host.submissions.length, 0)
      keyClick(Qt.Key_Return, Qt.ControlModifier)
      tryCompare(host.submissions, "length", 1)
      compare(host.submissions[0].goal, host.orchestratorGoal)
      compare(host.submissions[0].mode, data.mode)
    }
    function test_answersIncludedExactlyOnceOnStartAndRetry() {
      answer.forceActiveFocus()
      const answers = ["Keyboard list", "", "Keep existing keys", "Run the Qt tests",
        "Which fallback row?", "One worker per view"]
      const expected = host.orchestratorGoal + "\n\nScope — Keyboard list\nConstraints — Keep existing keys"
        + "\nSuccess checks — Run the Qt tests\nOpen questions — Which fallback row?\nResponsibilities — One worker per view"
      for (let i = 0; i < answers.length; ++i) {
        compare(guide.step, i)
        verify(answer.activeFocus)
        answer.text = answers[i]
        keyClick(Qt.Key_Return)
        compare(host.submissions.length, 0)
      }
      verify(!guide.expanded)
      compare(guide.details.length, 5)
      compare(goal.text, host.orchestratorGoal)
      panel.start()
      panel.start()
      compare(host.submissions.length, 2)
      for (const spec of host.submissions) {
        compare(spec.goal, expected)
        compare(spec.concurrency, 2)
        compare(spec.budget, 6)
        compare(spec.roles, host.orchestratorRoles)
      }
      compare(goal.text, "Keep selection on refresh")
    }
    function test_backReviewClearAndSubmitCurrentAnswer() {
      answer.text = "Old"
      press("nextQuestion")
      press("previousQuestion")
      compare(answer.text, "Old")
      answer.text = "New"
      press("finishQuestions")
      press("editAnswers")
      compare(answer.text, "New")
      answer.text = "Final"
      panel.start()
      compare(host.submissions[0].goal, host.orchestratorGoal + "\n\nScope — Final")
      press("finishQuestions")
      verify(!guide.expanded)
      press("clearAnswers")
      compare(guide.details.length, 0)
      panel.start()
      compare(host.submissions[1].goal, host.orchestratorGoal)
    }
    function test_cannotReplaceGoalOrFollowAnotherRunOrDevice() {
      goal.text = " "
      answer.text = "Not a goal"
      panel.start()
      compare(host.submissions.length, 0)
      host.workspaceDirectory = "/other"
      compare(answer.text, "")
      answer.text = "Project context"
      press("nextQuestion")
      host.currentDeviceId = "other"
      compare(guide.details.length, 0)
      compare(guide.step, 0)
      answer.text = "Private draft"
      panel.open = false
      panel.open = true
      compare(answer.text, "")
      compare(guide.details.length, 0)
      compare(host.submissions.length, 0)
    }
  }
}
