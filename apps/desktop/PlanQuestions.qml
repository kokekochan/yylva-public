import QtQuick
import QtQuick.Layouts

// A local draft. The goal editor and the daemon only see a complete goal
// when the user explicitly starts the run.
ColumnLayout {
  id: root
  required property var theme
  required property string contextKey
  property int step: 0
  property var answers: []
  readonly property var questions: [
    { topic: "Scope", ask: "Where should we focus?", hint: "A feature, folder or workflow" },
    { topic: "Users", ask: "Who needs this, and why?", hint: "Who will use the result?" },
    { topic: "Constraints", ask: "What should stay untouched?", hint: "APIs, behavior or dependencies" },
    { topic: "Success checks", ask: "How will we know it works?", hint: "Tests or expected behavior" },
    { topic: "Open questions", ask: "What still needs a decision?", hint: "What should we ask before acting?" },
    { topic: "Responsibilities", ask: "Who should own each part?", hint: "Tasks, handoffs or review roles" }
  ]
  readonly property bool expanded: step < questions.length
  readonly property var question: questions[step] || null
  readonly property var details: {
    const lines = []
    for (let i = 0; i < questions.length; i++) {
      const value = (i === step ? answer.text : answers[i] || "").trim()
      if (value) lines.push(questions[i].topic + " — " + value)
    }
    return lines
  }
  signal finished()
  spacing: theme.space.xs

  function reset() {
    answers = []
    step = 0
    answer.clear()
  }

  function move(next) {
    if (expanded) {
      const copy = answers.slice()
      copy[step] = answer.text.trim()
      answers = copy
    }
    step = next
    answer.text = answers[step] || ""
    if (expanded) answer.forceActiveFocus()
    else finished()
  }

  function withAnswers(goal) {
    return goal.trim() + (details.length ? "\n\n" + details.join("\n") : "")
  }

  onContextKeyChanged: if (answer) reset()

  component Action: TerminalButton {
    theme: root.theme
    compact: true
  }
  RowLayout {
    Layout.fillWidth: true
    spacing: root.theme.space.sm
    TerminalText {
      visible: root.expanded
      theme: root.theme
      small: true
      color: root.theme.accent
      text: (root.step + 1) + "/" + root.questions.length
    }
    TerminalText {
      objectName: "planningQuestion"
      Layout.fillWidth: true
      theme: root.theme
      text: root.question?.ask || (root.details.length ? root.details.length
        + (root.details.length === 1 ? " answer included" : " answers included") : "Optional questions")
      wrapMode: Text.Wrap
    }
    Action {
      objectName: "finishQuestions"
      visible: root.expanded
      text: root.details.length ? "Finish" : "Skip all"
      flat: true
      onClicked: root.move(root.questions.length)
    }
    Action {
      objectName: "clearAnswers"
      visible: !root.expanded && root.details.length > 0
      flat: true
      text: "Clear"
      onClicked: root.answers = []
    }
    Action {
      objectName: "editAnswers"
      visible: !root.expanded
      text: root.details.length ? "Review" : "Guide me"
      onClicked: root.move(0)
    }
  }
  RowLayout {
    Layout.fillWidth: true
    visible: root.expanded
    spacing: root.theme.space.xs
    Action {
      objectName: "previousQuestion"
      visible: root.step > 0
      text: "Back"
      onClicked: root.move(root.step - 1)
    }
    TerminalField {
      id: answer
      objectName: "planningAnswer"
      Layout.fillWidth: true
      Layout.minimumWidth: 0
      theme: root.theme
      Accessible.name: root.question?.ask || ""
      placeholderText: root.question?.hint || ""
      onAccepted: root.move(root.step + 1)
    }
    Action {
      objectName: "nextQuestion"
      text: !answer.text.trim() ? "Skip" : root.step + 1 === root.questions.length ? "Done" : "Next"
      onClicked: root.move(root.step + 1)
    }
  }
}
