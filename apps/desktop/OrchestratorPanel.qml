import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import "ThemeTokens.js" as Tokens
import "Orchestrator.js" as RunForm

// Compose a new run here. Existing runs, including their approval controls,
// live in the run view. Opening a second form never cancels a previous run.
Rectangle {
  id: root
  required property var panelRoot
  property bool open: false
  readonly property var theme: panelRoot.tokens
  readonly property var roles: panelRoot.orchestratorRoles
  readonly property string mode: panelRoot.orchestratorMode
  readonly property bool team: mode === "team"
  readonly property bool narrow: width < 640
  readonly property bool picking: planner.popupOpen || executor.popupOpen || verifier.popupOpen || workers.popupOpen
  readonly property var currentChoice: panelRoot.orchestratorModelChoices.find(o => o.value === panelRoot.currentModelKey)
  readonly property bool profile: RunForm.profileDefault(panelRoot.client, panelRoot.orchestratorModelChoices)
  readonly property string roleProblem: RunForm.roleProblem(panelRoot.currentDeviceId, mode, roles, panelRoot.orchestratorModelChoices, profile)
  readonly property bool valid: !picking && !roleProblem && !panelRoot.creatingRun && !!goalInput.text.trim() && (!team ||
    (concurrencyInput.acceptableInput && budgetInput.acceptableInput))
  property string pickedRole: ""
  signal closeRequested()

  visible: open
  color: theme.background
  border.color: theme.border
  Keys.onEscapePressed: closeRequested()
  onOpenChanged: if (open) {
    pickedRole = ""
    goalInput.text = panelRoot.orchestratorGoal
    goalInput.forceActiveFocus()
  }
  function start() {
    if (!valid) return
    panelRoot.startOrchestratedRun({
      goal: guide.withAnswers(goalInput.text), mode: mode, roles: roles,
      budget: team ? Number(budgetInput.text) : 0,
      concurrency: Number(concurrencyInput.text) || 2
    })
  }
  Shortcut { sequence: "Ctrl+Return"; enabled: root.visible && root.enabled && !root.picking; onActivated: root.start() }
  Timer { id: clearFeedback; interval: 4000; onTriggered: root.pickedRole = "" }

  component Line: Text {
    textFormat: Text.PlainText
    color: root.theme.muted
    font.family: root.theme.fontFamily
    font.pixelSize: Tokens.type.label
  }
  component Model: RolePicker {
    required property string role
    objectName: "role-" + role
    options: root.panelRoot.orchestratorModelChoices
    selected: multiple ? (root.roles.workers || []) : [root.roles[role]]
    theme: root.theme
    Layout.alignment: Qt.AlignTop
    onPicked: values => {
      if (multiple) root.panelRoot.setOrchestratorWorkers(values)
      else root.panelRoot.setOrchestratorRole(role, values[0])
      const routes = options.filter(o => values.includes(o.value)).map(o => o.display)
      root.pickedRole = routes.length ? label + " · " + routes.join(", ") : ""
      clearFeedback.restart()
    }
  }

  ColumnLayout {
    anchors.fill: parent
    anchors.margins: root.narrow ? 12 : 20
    spacing: Tokens.space.md
    RowLayout {
      Layout.fillWidth: true
      Line {
        text: "Orchestrate"
        font.pixelSize: Tokens.type.title
        color: root.theme.foreground
        font.bold: true
        Layout.fillWidth: true
      }
      TerminalButton {
        text: "Close  Esc"
        theme: root.theme
        flat: true
        onClicked: root.closeRequested()
      }
    }
    ScrollView {
      id: scroll
      Layout.fillWidth: true
      Layout.fillHeight: true
      clip: true
      contentWidth: availableWidth
      contentHeight: form.implicitHeight
      ColumnLayout {
        id: form
        width: scroll.availableWidth
        spacing: Tokens.space.md
        RowLayout {
          Layout.fillWidth: true
          spacing: Tokens.space.xs
          Repeater {
            model: ["Plan", "Pair", "Team", "Boost"]
            delegate: TerminalButton {
              required property string modelData
              text: modelData
              theme: root.theme
              compact: root.narrow
              selected: modelData.toLowerCase() === root.mode
              onClicked: {
                root.panelRoot.orchestratorMode = modelData.toLowerCase()
                root.panelRoot.saveState()
              }
            }
          }
        }
        Line {
          Layout.fillWidth: true
          text: root.mode === "plan" ? "Read the workspace and propose a plan."
            : root.mode === "team" ? "Plan, work in parallel, verify tasks and combine the results."
            : root.mode === "boost" ? "Challenge the plan and verify the result."
            : "Plan, execute and review the changes."
          wrapMode: Text.Wrap
        }
        Line {
          Layout.fillWidth: true
          text: root.panelRoot.workspaceDirectory
          color: root.theme.accent
          elide: Text.ElideLeft
        }
        ScrollView {
          Layout.fillWidth: true
          Layout.preferredHeight: root.narrow ? 88 : 124
          clip: true
          TextArea {
            id: goalInput
            objectName: "goalInput"
            textFormat: Text.PlainText
            wrapMode: TextArea.Wrap
            placeholderText: "What should this run accomplish?"
            Accessible.name: "Run goal"
            font.family: root.theme.fontFamily
            font.pixelSize: Tokens.type.body
            padding: Tokens.space.md
            color: root.theme.foreground
            placeholderTextColor: root.theme.muted
            selectionColor: root.theme.accent
            selectedTextColor: root.theme.onAccent
            background: Rectangle {
              color: root.theme.surface
              border.color: goalInput.activeFocus ? root.theme.accent : root.theme.border
            }
            onTextChanged: if (activeFocus) root.panelRoot.orchestratorGoal = text
          }
        }
        PlanQuestions {
          id: guide
          objectName: "planQuestions"
          Layout.fillWidth: true
          theme: root.theme
          contextKey: JSON.stringify([root.open, root.panelRoot.currentDeviceId, root.panelRoot.workspaceDirectory])
          enabled: !root.panelRoot.creatingRun
          onFinished: goalInput.forceActiveFocus()
        }
        Line {
          visible: root.profile
          Layout.fillWidth: true
          color: root.theme.accent
          text: "Codex · All roles use the model configured in this profile."
          wrapMode: Text.Wrap
        }
        GridLayout {
          visible: !root.profile
          Layout.fillWidth: true
          uniformCellWidths: true
          columns: root.narrow ? 1 : 2
          columnSpacing: Tokens.space.md
          rowSpacing: Tokens.space.sm
          Model { id: planner; label: "Orchestrator"; role: "orchestrator" }
          Model { id: executor; label: "Executor"; role: "executor"; visible: root.mode !== "plan" }
          Model { id: verifier; label: "Verifier"; role: "verifier"; visible: root.mode !== "plan" }
          Model { id: workers; label: "Workers"; role: "workers"; multiple: true; visible: root.team }
        }
        RowLayout {
          visible: root.team
          spacing: Tokens.space.sm
          Line { text: "Parallel" }
          TerminalField {
            id: concurrencyInput
            Accessible.name: "Parallel tasks, 1 to 8"
            theme: root.theme
            Layout.preferredWidth: 48
            validator: IntValidator { bottom: 1; top: 8 }
            text: String(root.panelRoot.orchestratorConcurrency)
            onTextEdited: if (acceptableInput) root.panelRoot.orchestratorConcurrency = Number(text)
          }
          Line { text: "Budget USD" }
          TerminalField {
            id: budgetInput
            Accessible.name: "Budget in US dollars"
            theme: root.theme
            Layout.preferredWidth: 84
            validator: RegularExpressionValidator { regularExpression: /[0-9]+(\.[0-9]{1,2})?/ }
            text: String(root.panelRoot.orchestratorBudget || 0)
            onTextEdited: if (acceptableInput) root.panelRoot.orchestratorBudget = Number(text)
          }
        }
        TerminalButton {
          theme: root.theme
          visible: !root.profile && root.mode !== "plan"
          text: "Use current model for all roles"
          enabled: !!root.currentChoice
          tooltipText: root.currentChoice?.display || ""
          onClicked: {
            root.panelRoot.useCurrentModelForRoles()
            root.pickedRole = "All roles · " + root.currentChoice.display
            clearFeedback.restart()
          }
        }
        Line {
          Layout.fillWidth: true
          visible: !!text
          color: root.theme.danger
          text: root.roleProblem || root.panelRoot.errorText
          wrapMode: Text.Wrap
        }
      }
    }
    RowLayout {
      Layout.fillWidth: true
      Line {
        Layout.fillWidth: true
        Layout.minimumWidth: 0
        text: root.pickedRole || "Ctrl+Enter"
        color: root.pickedRole ? root.theme.accent : root.theme.muted
        elide: Text.ElideMiddle
      }
      TerminalButton {
        text: "Start run"
        theme: root.theme
        primary: true
        enabled: root.valid
        onClicked: root.start()
      }
    }
  }
}
