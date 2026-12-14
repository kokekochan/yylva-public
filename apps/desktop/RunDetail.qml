import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import "RunRows.js" as Rows
import "ThemeTokens.js" as Tokens

Item {
  id: root
  objectName: "runDetail"
  required property var workspace
  required property var snapshot
  required property var theme
  readonly property var run: snapshot.run
  readonly property bool narrow: width < 738
  property int page: 0
  property bool evidenceOnly: false
  property bool inspected: false
  readonly property var actions: [back, timelineTab, tasksTab, planTab, changesTab, approve,
      pause, resume, cancel, retry, create, exportRun, saveNote, diffTab, checksTab, artifactsTab, filesTab, reviewsTab]
  readonly property bool canAct: visible && enabled && snapshot.available && !snapshot.terminal

  function focusFirst() {
    if (evidenceOnly && narrow) backButton.forceActiveFocus(Qt.ShortcutFocusReason)
    else if (page === 1) tasks.forceActiveFocus(Qt.ShortcutFocusReason)
    else if (page === 2) document.forceActiveFocus(Qt.ShortcutFocusReason)
    else timeline.forceActiveFocus(Qt.ShortcutFocusReason)
  }
  function show(index) {
    evidenceOnly = false
    page = index
    if (index === 2) inspected = !!run?.plan
    focusFirst()
  }
  function showEvidence(index) {
    evidenceOnly = true
    evidence.page = index
  }

  Connections {
    target: root.snapshot
    function onRunIdChanged() {
      root.page = 0
      root.evidenceOnly = false
      root.inspected = false
      note.clear()
      tasks.expanded = ""
      evidence.reset()
    }
    function onRunChanged() { root.inspected = false }
    function onNoteRecorded() { note.clear() }
  }
  onVisibleChanged: if (!visible) { inspected = false; note.clear() }

  component Command: ViewAction {
    listen: root.workspace.listen && root.visible && root.enabled && !root.workspace.busy
  }
  Command {
    id: back
    objectName: "backToInbox"
    text: root.narrow && root.evidenceOnly ? "Back to run" : "Inbox"
    shortcut: "Alt+Backspace"
    onTriggered: {
      if (root.narrow && root.evidenceOnly) root.evidenceOnly = false
      else root.workspace.appRoot.showInbox()
    }
  }
  Command { id: timelineTab; objectName: "timeline"; text: "Timeline"; shortcut: "Alt+2"; onTriggered: root.show(0) }
  Command { id: tasksTab; objectName: "tasks"; text: "Tasks"; shortcut: "Alt+3"; onTriggered: root.show(1) }
  Command { id: planTab; objectName: "plan"; text: "Plan"; shortcut: "Alt+4"; onTriggered: root.show(2) }
  Command { id: changesTab; objectName: "changes"; text: "Changes"; shortcut: "Alt+5"; onTriggered: root.showEvidence(0) }
  Command { id: diffTab; objectName: "diff"; text: "Preview diff"; shortcut: "Alt+D"; onTriggered: root.showEvidence(0) }
  Command { id: filesTab; objectName: "files"; text: "Files"; shortcut: "Alt+F"; onTriggered: root.showEvidence(1) }
  Command { id: checksTab; objectName: "checks"; text: "Checks"; shortcut: "Alt+K"; onTriggered: root.showEvidence(2) }
  Command { id: artifactsTab; objectName: "artifacts"; text: "Artifacts"; shortcut: "Alt+J"; onTriggered: root.showEvidence(3) }
  Command { id: reviewsTab; objectName: "reviews"; text: "Reviews"; shortcut: "Alt+H"; onTriggered: root.showEvidence(4) }
  Command {
    id: approve
    objectName: "approvePlan"
    text: "Approve plan"
    shortcut: "Alt+A"
    enabled: root.canAct && root.snapshot.canApprove && root.inspected && root.page === 2 && !(root.narrow && root.evidenceOnly)
    onTriggered: root.snapshot.ask("approve", text)
  }
  Command {
    id: pause
    objectName: "pause"
    text: "Pause"
    shortcut: "Alt+P"
    enabled: root.canAct && root.run?.status === "running"
    onTriggered: root.snapshot.ask("pause", text)
  }
  Command {
    id: resume
    objectName: "resume"
    text: "Resume"
    shortcut: "Alt+S"
    enabled: root.canAct && root.run?.status === "paused"
    onTriggered: root.snapshot.ask("resume", text)
  }
  Command {
    id: cancel
    objectName: "cancel"
    text: "Cancel run"
    shortcut: "Alt+X"
    enabled: root.canAct
    onTriggered: root.snapshot.ask("cancel", text)
  }
  Command {
    id: retry
    objectName: "retryTask"
    text: "Retry task"
    shortcut: "Alt+Y"
    enabled: root.snapshot.available && root.page === 1 && tasks.chosen?.status === "failed"
    onTriggered: root.snapshot.ask("retry", text, tasks.chosen.id)
  }
  Command {
    id: create
    objectName: "createReview"
    text: "Create review"
    shortcut: "Alt+C"
    enabled: root.snapshot.available && root.run?.status === "done" && root.run?.mode !== "plan"
      && !root.snapshot.loading && !root.snapshot.review && root.snapshot.missing.indexOf("reviews") < 0
    onTriggered: root.snapshot.ask("review", text)
  }
  Command {
    id: exportRun
    objectName: "export"
    text: "Export"
    shortcut: "Ctrl+Shift+E"
    enabled: root.snapshot.available && !!root.run && root.workspace.appRoot.activeRun?.id === root.run.id
    onTriggered: {
      root.workspace.appRoot.exportOrchestratorRun()
      root.snapshot.notice = root.workspace.appRoot.statusText
    }
  }
  Command {
    id: saveNote
    objectName: "saveNote"
    text: "Save note"
    shortcut: "Ctrl+Return"
    enabled: root.canAct && !!note.text.trim()
    onTriggered: root.snapshot.ask("note", text, note.text.trim())
  }

  RowLayout {
    anchors.fill: parent
    spacing: 0
    ColumnLayout {
      visible: !root.narrow || !root.evidenceOnly
      Layout.fillWidth: true
      Layout.fillHeight: true
      Layout.preferredWidth: 450
      Layout.minimumWidth: 0
      Layout.margins: root.narrow ? 12 : 16
      spacing: 12
      RowLayout {
        Layout.fillWidth: true
        PatchButton { id: backButton; theme: root.theme; flat: true; command: back; text: "‹ Inbox" }
        TerminalText {
          Layout.fillWidth: true
          theme: root.theme
          text: "#" + root.snapshot.runId.slice(-8) + "  " + Rows.project(root.run?.workspace)
          muted: true
          small: true
        }
        TerminalText {
          theme: root.theme
          text: Rows.label(root.run?.status)
          color: root.theme.accent
          small: true
          Layout.maximumWidth: root.narrow ? 140 : 168
        }
      }
      TerminalText {
        Layout.fillWidth: true
        theme: root.theme
        font.pixelSize: Tokens.type.title
        font.bold: true
        maximumLineCount: 3
        wrapMode: Text.Wrap
        text: root.run?.goal || (root.snapshot.loading ? "Loading run…" : "Run unavailable")
      }
      TerminalText {
        visible: !!text
        Layout.fillWidth: true
        theme: root.theme
        wrapMode: Text.Wrap
        small: true
        maximumLineCount: 4
        text: root.snapshot.error || root.snapshot.notice || root.run?.error ||
          (root.snapshot.missing.length ? "Unavailable  " + root.snapshot.missing.join(", ") : "")
      }

      RowLayout {
        Layout.fillWidth: true
        spacing: 4
        Repeater {
          model: [timelineTab, tasksTab, planTab, changesTab]
          delegate: PatchButton {
            required property int index
            required property var modelData
            theme: root.theme
            command: modelData
            visible: index !== 3 || root.narrow
            horizontalPadding: root.narrow ? 6 : 8
            flat: true
            selected: root.page === index
            text: command.text + (index === 1 && !root.narrow ? " [" + (root.run?.tasks.length || 0) + "]" : "")
          }
        }
      }
      Rectangle { Layout.fillWidth: true; height: 1; color: root.theme.border }
      RunTimeline {
        id: timeline
        Layout.fillHeight: true
        Layout.fillWidth: true
        visible: root.page === 0
        theme: root.theme
        events: root.snapshot.events
      }
      RunTasks {
        id: tasks
        Layout.fillHeight: true
        Layout.fillWidth: true
        visible: root.page === 1
        theme: root.theme
        run: root.run
      }
      Flickable {
        id: document
        Layout.fillHeight: true
        Layout.fillWidth: true
        clip: true
        visible: root.page === 2
        contentHeight: scope.implicitHeight + 24
        boundsBehavior: Flickable.StopAtBounds
        Accessible.name: "Plan and task scope"
        activeFocusOnTab: true
        ScrollBar.vertical: ScrollBar {}
        Keys.onDownPressed: contentY = Math.max(0, Math.min(contentHeight - height, contentY + 36))
        Keys.onUpPressed: contentY = Math.max(0, contentY - 36)
        onVisibleChanged: contentY = 0
        Text {
          id: scope
          x: 8
          y: 8
          width: document.width - 24
          text: Rows.planText(root.run)
          textFormat: Text.PlainText
          wrapMode: Text.Wrap
          font.family: root.theme.fontFamily
          font.pixelSize: Tokens.type.body
          color: root.theme.foreground
          onTextChanged: document.contentY = 0
        }
        Rectangle {
          parent: document
          width: 2
          height: document.height
          color: root.theme.accent
          visible: document.activeFocus
        }
      }
      TerminalButton {
        visible: root.narrow && !!root.snapshot.review
        enabled: root.workspace.reviewAction.enabled
        Layout.fillWidth: true
        primary: true
        theme: root.theme
        text: "Review changes  Alt+R"
        onClicked: root.workspace.reviewAction.trigger()
      }
      TerminalButton {
        visible: root.snapshot.canApprove && !approve.enabled
        Layout.fillWidth: true
        text: "Inspect plan  Alt+4"
        theme: root.theme
        primary: true
        onClicked: planTab.trigger()
      }
      Flow {
        Layout.fillWidth: true
        spacing: 4
        Repeater {
          model: [approve, resume, pause, create, retry, exportRun, cancel]
          delegate: PatchButton {
            required property var modelData
            theme: root.theme
            command: modelData
            visible: modelData.enabled
            primary: modelData === approve || modelData === resume
          }
        }
      }
      RowLayout {
        Layout.fillWidth: true
        visible: !root.snapshot.terminal && !!root.run
        TerminalField {
          id: note
          objectName: "runNote"
          Layout.fillWidth: true
          Layout.minimumWidth: 0
          theme: root.theme
          placeholderText: "Note for run history"
          onAccepted: saveNote.trigger()
        }
        PatchButton { command: saveNote; theme: root.theme }
      }
    }
    Rectangle {
      Layout.fillHeight: true
      implicitWidth: 1
      visible: !root.narrow
      color: root.theme.border
    }
    ColumnLayout {
      Layout.fillHeight: true
      Layout.fillWidth: true
      Layout.preferredWidth: 455
      Layout.minimumWidth: 0
      Layout.margins: root.narrow ? 12 : 16
      visible: !root.narrow || root.evidenceOnly
      PatchButton { visible: root.narrow; theme: root.theme; command: back }
      RunEvidence {
        id: evidence
        Layout.fillHeight: true
        Layout.fillWidth: true
        Layout.minimumWidth: 0
        snapshot: root.snapshot
        theme: root.theme
        workspace: root.workspace
      }
    }
  }
}
