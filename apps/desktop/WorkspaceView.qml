import QtQuick
import QtQuick.Layouts
import "RunRows.js" as Rows
import "ThemeTokens.js" as Tokens

Item {
  id: root
  required property var appRoot
  required property var client
  required property bool shortcutsEnabled
  readonly property var theme: appRoot.tokens
  readonly property bool detail: appRoot.managerView === "run"
  readonly property bool narrow: width < (detail ? 925 : 748)
  readonly property bool wide: width >= 1080
  readonly property bool canSee: visible && (appRoot.opened || appRoot.standaloneMode)
  readonly property bool listen: shortcutsEnabled && visible && enabled
  readonly property bool busy: !!decision || !!snapshot.pending
  readonly property int inboxCount: inbox.count
  readonly property alias inbox: inbox
  readonly property alias snapshot: snapshot
  readonly property alias reviewAction: reviewAction
  readonly property var attentionActions: [seen, later, resolve]
  readonly property var actions: busy ? confirm.actions : [refreshAction, filterAction, projectAction, clearAction, reviewAction]
    .concat(detail ? runView.actions : [previewAction, openAction].concat(attentionActions))
  property bool preview: false
  property var decision: null
  property string requestedReviewRun: ""

  function openRow(row) {
    if (!row) return
    if (!row.id) { preview = true; return }
    preview = false
    appRoot.showRun(row.id)
  }
  function allRuns(value) {
    preview = false
    inbox.runsOnly = value
    Qt.callLater(focusFirst)
  }
  function focusFirst() {
    if (busy) return
    if (detail) runView.focusFirst()
    else if (list.visible) list.focusFirst()
  }
  function refresh() {
    inbox.refresh()
    snapshot.refresh()
  }
  function mark(action, title) {
    const current = inbox.current
    if (!current?.item || busy) return
    decision = { id: current.item.id, action: action, title: title, summary: current.title + "\n" + current.reason }
  }
  function reviewRun(id) {
    if (!detail || id !== snapshot.runId || !snapshot.connected || busy) return
    requestedReviewRun = id
    snapshot.refresh()
  }
  function openReview(id) {
    if (!snapshot.run || !id) return
    appRoot.showReview(id, snapshot.run.id)
  }
  onDetailChanged: {
    preview = false
    decision = null
    if (detail) inbox.focusRun(appRoot.managerRunId)
  }
  onCanSeeChanged: if (!canSee) { decision = null; preview = false; requestedReviewRun = "" }
  onPreviewChanged: if (!preview && visible) Qt.callLater(focusFirst)
  Connections {
    target: root.appRoot
    function onManagerRunIdChanged() { inbox.focusRun(root.appRoot.managerRunId) }
  }
  InboxModel {
    id: inbox
    client: root.client
    active: root.canSee
    onIndexChanged: if (index < 0) root.preview = false
  }
  RunSnapshot {
    id: snapshot
    client: root.client
    active: root.canSee && (root.detail || !root.narrow || root.preview)
    detailed: root.detail
    runId: root.detail ? root.appRoot.managerRunId : (inbox.current?.id || "")
    onLoaded: value => {
      if (root.detail && root.canSee && value.id === root.appRoot.managerRunId)
        root.appRoot.syncDaemonRun(value)
    }
    onRunIdChanged: root.requestedReviewRun = ""
    onConnectedChanged: if (!connected) root.requestedReviewRun = ""
    onRefreshed: {
      if (!root.requestedReviewRun) return
      const requested = root.requestedReviewRun
      root.requestedReviewRun = ""
      if (root.detail && requested === runId && available) {
        if (review) root.openReview(review.id)
        else if (!missing.length) notice = "This run has no review yet."
      }
    }
    onChanged: inbox.refresh()
    onReviewCreated: id => root.openReview(id)
  }

  component Command: ViewAction {
    listen: root.listen && !root.busy
  }
  Command {
    id: refreshAction
    objectName: "refresh"
    shortcut: "F5"
    text: "Refresh"
    onTriggered: root.refresh()
  }
  Command {
    id: filterAction
    objectName: "filter"
    shortcut: "Ctrl+F"
    text: "Find a run"
    enabled: list.visible
    onTriggered: list.openFilter()
  }
  Command {
    id: previewAction
    objectName: "preview"
    shortcut: "Alt+P"
    text: "Preview item"
    enabled: !root.detail && root.narrow && !!inbox.current
    onTriggered: root.preview = !root.preview
  }
  Command {
    id: projectAction
    objectName: "projects"
    shortcut: "Alt+Shift+P"
    text: "Filter by project"
    enabled: rail.visible
    onTriggered: rail.focusProjects()
  }
  Command {
    id: clearAction
    objectName: "clearFilters"
    shortcut: "Alt+Shift+F"
    text: "Clear run filters"
    enabled: list.visible && (!!inbox.project || !!inbox.filter)
    onTriggered: list.clearFilters()
  }
  Command {
    id: openAction
    objectName: "openRun"
    shortcut: "Alt+Return"
    text: "Open selected run"
    enabled: !root.detail && !!inbox.current?.id
    onTriggered: root.openRow(inbox.current)
  }
  Command {
    id: reviewAction
    objectName: "openReview"
    text: "Review changes"
    shortcut: "Alt+R"
    enabled: snapshot.available && !!snapshot.review
    onTriggered: root.openReview(snapshot.review.id)
  }
  component AttentionCommand: Command {
    property string verb: ""
    enabled: !root.detail && !!inbox.current?.item && !inbox.writing && !inbox.error
      && inbox.current.item.status !== (verb === "ack" ? "acknowledged" : verb === "snooze" ? "snoozed" : "resolved")
    onTriggered: root.mark(verb, text)
  }
  AttentionCommand { id: seen; objectName: "ack"; text: "Mark seen"; shortcut: "Alt+M"; verb: "ack" }
  AttentionCommand { id: later; objectName: "later"; text: "Snooze 1h"; shortcut: "Alt+S"; verb: "snooze" }
  AttentionCommand { id: resolve; objectName: "resolve"; text: "Resolve"; shortcut: "Alt+X"; verb: "resolve" }
  Shortcut {
    enabled: root.listen && !root.busy && !root.detail && root.preview && root.narrow
    sequence: "Esc"
    onActivated: root.preview = false
  }

  component Divider: Rectangle {
    Layout.fillHeight: true
    implicitWidth: 1
    color: root.theme.border
  }

  RowLayout {
    anchors.fill: parent
    spacing: 0
    enabled: !root.busy
    WorkspaceRail {
      id: rail
      objectName: "workspaceRail"
      Layout.fillWidth: false
      Layout.fillHeight: true
      Layout.preferredWidth: 176
      Layout.margins: Tokens.space.sm
      visible: !root.detail && root.wide && root.appRoot.sidebarOpen
      appRoot: root.appRoot
      inbox: root.inbox
      onFilterPicked: list.focusFirst()
    }
    Divider { visible: rail.visible }
    InboxList {
      id: list
      objectName: "runListPane"
      Layout.fillHeight: true
      Layout.fillWidth: !root.detail
      Layout.minimumWidth: 0
      Layout.preferredWidth: root.detail ? Math.min(328, Math.round(root.width * 0.26)) : 480
      visible: !root.narrow || (!root.detail && !root.preview)
      store: inbox
      theme: root.theme
      dense: root.detail
      projectRailVisible: rail.visible
      runId: root.appRoot.managerRunId
      previewVisible: !root.narrow
      onOpenRow: row => root.openRow(row)
      onPreviewRequested: if (root.narrow && inbox.current && !root.detail) root.preview = true
      onChat: root.appRoot.showChat()
    }
    Divider { visible: list.visible && (runView.visible || summary.visible) }
    RunSummary {
      id: summary
      objectName: "runSummary"
      Layout.minimumWidth: 0
      visible: !root.detail && !!inbox.current && (!root.narrow || root.preview)
      Layout.fillHeight: true
      Layout.fillWidth: root.narrow
      Layout.preferredWidth: root.narrow ? 320 : Math.max(292, Math.min(408, Math.round(root.width * 0.3)))
      Layout.margins: root.narrow ? Tokens.space.md : Tokens.space.lg
      theme: root.theme
      row: inbox.current
      workspace: root
      snapshot: root.snapshot
      narrow: root.narrow
    }
    RunDetail {
      id: runView
      visible: root.detail
      Layout.fillHeight: true
      Layout.fillWidth: true
      Layout.minimumWidth: 0
      workspace: root
      snapshot: root.snapshot
      theme: root.theme
    }
  }

  PatchConfirm {
    id: confirm
    visible: root.busy
    theme: root.theme
    shortcutsEnabled: root.listen
    title: root.decision?.title || snapshot.pending?.title || ""
    message: root.decision ? root.decision.summary :
      snapshot.pending ? [snapshot.run?.goal || "", "Run " + snapshot.runId + "  ·  revision " + snapshot.run?.revision,
        snapshot.pending.action === "approve" ? Rows.planText(snapshot.run) :
        snapshot.pending.action === "note" ? "This note is saved in history only.\n" + snapshot.pending.payload :
        snapshot.pending.action === "cancel" ? "Stop this run and cancel its remaining tasks." : snapshot.pending.payload].join("\n\n") : ""
    onConfirmed: {
      if (root.decision) {
        const choice = root.decision
        root.decision = null
        inbox.mark(choice.id, choice.action)
      } else snapshot.confirm()
      root.focusFirst()
    }
    onCancelled: {
      root.decision = null
      snapshot.pending = null
      root.focusFirst()
    }
  }
}
