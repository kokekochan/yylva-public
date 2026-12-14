import QtQuick
import QtQuick.Layouts
import qs.Ui
import "ThemeTokens.js" as Tokens

// The tray and standalone window share one focus and navigation stack.
PanelKeyCatcher {
  id: view
  required property var appRoot
  property var keyboardPanel: null
  property var gitPanelItem: null
  property alias input: chat.input
  property alias palette: palette
  property alias actionPrompt: actionPrompt
  readonly property var theme: appRoot.tokens
  readonly property real headerHeight: header.height
  readonly property bool inChat: appRoot.managerView === "chat"
  readonly property bool inReview: appRoot.managerView === "review"
  readonly property bool modal: appRoot.orchestratorOpen || appRoot.changelogOpen || actionPrompt.open
    || appRoot.agentsOpen || appRoot.chatSetup.open || preview.visible || chat.picker.popupOpen
  readonly property bool listening: visible && enabled && !modal && !appRoot.paletteOpen
  readonly property bool normal: listening && !appRoot.gitOpen && !exclusiveActions
  readonly property var contextActions: appRoot.gitOpen ? (gitPanelItem?.actions || []) :
    inReview ? review.actions : inChat ? [restoreDraft] : workspace.actions
  readonly property bool exclusiveActions: contextActions.some(a => a.objectName === "patch.confirm")
  blocked: inChat && input.activeFocus || appRoot.paletteOpen || modal || appRoot.gitOpen || exclusiveActions
  onCloseRequested: back()
  onVisibleChanged: if (!visible && appRoot?.chatSetup?.open) appRoot.chatSetup.hide()

  function back() {
    if (appRoot.gitOpen) appRoot.gitOpen = false
    else if (inReview && appRoot.reviewOrigin) appRoot.showRun(appRoot.reviewOrigin)
    else if (inReview || appRoot.managerView === "run") showInbox()
    else appRoot.close()
  }
  function focusFirst() {
    if (!listening) return
    if (appRoot.gitOpen) gitPanelItem?.focusFirst()
    else if (inChat) appRoot.focusComposer()
    else if (inReview) review.focusFirst()
    else workspace.focusFirst()
  }
  function showInbox() {
    appRoot.showInbox()
    workspace.allRuns(false)
  }
  function showRuns() {
    appRoot.showInbox()
    workspace.allRuns(true)
  }
  function reviewRun(id) { workspace.reviewRun(id) }
  function pickEffort() {
    appRoot.showChat()
    Qt.callLater(chat.picker.pickEffort)
  }

  Connections {
    target: view.appRoot
    function onManagerViewChanged() { Qt.callLater(view.focusFirst) }
    function onGitOpenChanged() { Qt.callLater(view.focusFirst) }
  }
  onListeningChanged: if (listening) Qt.callLater(view.focusFirst)
  component Key: Shortcut {
    enabled: view.normal
    autoRepeat: false
  }
  component HeaderKey: Key {
    enabled: header.enabled
  }
  ViewAction {
    id: restoreDraft
    objectName: "restoreDraft"
    text: "Restore draft"
    shortcut: "Alt+Shift+D"
    enabled: view.inChat && !!view.appRoot.composer.restorableDraft
    listen: view.normal
    onTriggered: view.appRoot.composer.restoreDraft()
  }
  Key { sequence: "Ctrl+Shift+P"; enabled: view.listening; onActivated: appRoot.openPalette("all", "") }
  HeaderKey { sequence: "Ctrl+1"; onActivated: view.showInbox() }
  HeaderKey { sequence: "Ctrl+2"; onActivated: appRoot.showChat() }
  HeaderKey { sequence: "Ctrl+3"; onActivated: appRoot.gitOpen = !appRoot.gitOpen }
  HeaderKey { sequence: "Ctrl+4"; onActivated: appRoot.toggleAgents() }
  HeaderKey { sequence: "Alt+1"; onActivated: view.showRuns() }
  HeaderKey { sequence: "Ctrl+Shift+O"; onActivated: appRoot.openOrchestrator("", "") }
  Key { sequence: "Ctrl+K"; onActivated: appRoot.openPalette("models", "") }
  Key { sequence: "Ctrl+E"; enabled: view.normal && chat.picker.efforts.length > 0; onActivated: view.pickEffort() }
  Key { sequence: "Ctrl+R"; onActivated: appRoot.openPalette("history", "") }
  HeaderKey { sequence: "Ctrl+H"; onActivated: appRoot.openPalette("chats", "") }
  Key { sequence: "Ctrl+D"; onActivated: appRoot.openPalette("devices", "") }
  Key { sequence: "Ctrl+Alt+T"; onActivated: appRoot.openYylvaTerminal() }
  Key { sequence: "Ctrl+Shift+T"; enabled: view.normal && appRoot.tilingEnabled; onActivated: appRoot.newTiledTerminal(false) }
  Key { sequence: "Ctrl+Shift+L"; onActivated: appRoot.showChangelogPanel() }
  Key { sequence: "Ctrl+I"; onActivated: { appRoot.showChat(); appRoot.attachmentDialog.open() } }
  Key { sequence: "Ctrl+Shift+V"; onActivated: { appRoot.showChat(); appRoot.readClipboardImage() } }
  Key { sequence: "Ctrl+Return"; enabled: view.normal && view.inChat; onActivated: appRoot.sendFromInput() }
  Key { sequence: "Ctrl+L"; enabled: view.normal && view.inChat; onActivated: appRoot.clearView() }
  Key { sequence: "Ctrl+B"; onActivated: appRoot.toggleSidebar() }
  Key { sequence: "Ctrl+Tab"; onActivated: { appRoot.showChat(); appRoot.nextChat(1) } }
  Key { sequence: "Ctrl+Shift+Tab"; onActivated: { appRoot.showChat(); appRoot.nextChat(-1) } }

  Rectangle {
    anchors.fill: parent
    color: Qt.alpha(view.theme.background, view.appRoot.panelOpacity)
  }
  ColumnLayout {
    anchors.fill: parent
    spacing: 0
    enabled: !view.appRoot.orchestratorOpen && !view.appRoot.changelogOpen && !view.appRoot.chatSetup.open
      && !actionPrompt.open && !preview.visible
    WorkspaceHeader {
      id: header
      objectName: "workspaceHeader"
      Layout.fillWidth: true
      appRoot: view.appRoot
      runsOnly: workspace.inbox.runsOnly
      enabled: view.listening && !view.exclusiveActions
      onInboxRequested: view.showInbox()
      onRunsRequested: view.showRuns()
    }
    ChatSetupInvite {
      objectName: "setupInvite"
      Layout.fillWidth: true
      appRoot: view.appRoot
      visible: view.appRoot.chatSetup.invite && view.appRoot.managerView === "inbox"
        && !workspace.inbox.runsOnly && !view.appRoot.gitOpen
      enabled: view.normal
    }
    Item { Layout.fillHeight: true; visible: view.appRoot.gitOpen }
    WorkspaceView {
      id: workspace
      objectName: "workspaceView"
      Layout.fillWidth: true
      Layout.fillHeight: true
      appRoot: view.appRoot
      client: view.appRoot.client
      visible: !view.inChat && !view.inReview && !view.appRoot.gitOpen
      shortcutsEnabled: view.listening && !view.appRoot.gitOpen
    }
    ReviewView {
      id: review
      objectName: "reviewView"
      Layout.fillWidth: true
      Layout.fillHeight: true
      visible: view.inReview && !view.appRoot.gitOpen
      theme: view.theme
      accent: view.appRoot.accentColor
      client: workspace.client
      reviewId: view.appRoot.managerReviewId
      runId: view.appRoot.reviewOrigin
      shortcutsEnabled: view.listening && !view.appRoot.gitOpen
      onCloseRequested: view.back()
      onChanged: workspace.refresh()
    }
    ChatView {
      id: chat
      appRoot: view.appRoot
      Layout.fillWidth: true
      Layout.fillHeight: true
      Layout.margins: width < 560 ? 8 : 16
      visible: view.inChat && !view.appRoot.gitOpen
    }
    WorkspaceStatus {
      Layout.fillWidth: true
      visible: !view.appRoot.gitOpen
      enabled: view.listening && !view.exclusiveActions
      appRoot: view.appRoot
      client: workspace.client
      count: workspace.inboxCount
      restoreAction: restoreDraft
      viewHint: view.inChat ? "Enter  Send    Ctrl+I  Image" : view.inReview ? "Ctrl+F  Filter    Alt+T  Tree"
        : workspace.detail ? "Alt+Backspace  Inbox    Alt+R  Review" : "↑↓  Move    Enter  Open run"
    }
  }

  CommandPalette {
    id: palette
    anchors.fill: parent
    anchors.margins: 12
    visible: appRoot.paletteOpen
    z: 100
    panelRoot: appRoot
    accent: appRoot.accentColor
    onRunItem: item => appRoot.runPaletteItem(item)
    onClosed: appRoot.paletteOpen = false
  }

  OrchestratorPanel {
    anchors.fill: parent
    open: appRoot.orchestratorOpen
    enabled: !actionPrompt.open && !appRoot.changelogOpen
    z: 90
    panelRoot: appRoot
    onCloseRequested: appRoot.orchestratorOpen = false
  }

  Loader {
    anchors.fill: parent
    active: view.appRoot.chatSetup.open
    enabled: !actionPrompt.open && !view.appRoot.changelogOpen && !preview.visible
    focus: active && enabled
    z: 120
    sourceComponent: ChatSetupPanel {
      objectName: "chatSetupPanel"
      appRoot: view.appRoot
    }
  }

  FormPrompt {
    id: actionPrompt
    anchors.fill: parent
    z: 140
    panelRoot: appRoot
    form: appRoot.pendingForms.length > 0 ? appRoot.pendingForms[0] : null
    permission: appRoot.pendingForms.length > 0 ? null : appRoot.pendingPermission
    open: (appRoot.opened || appRoot.standaloneMode) && (appRoot.pendingForms.length > 0 || !!appRoot.pendingPermission)
  }

  ChangelogPanel {
    anchors.fill: parent
    z: 130
    panelRoot: appRoot
    entries: appRoot.changelogEntries
    open: appRoot.changelogOpen
    onClosed: appRoot.changelogOpen = false
    onRead: appRoot.markChangelogRead()
  }

  Rectangle {
    id: preview
    anchors.fill: parent
    visible: appRoot.previewImageUri !== ""
    z: 200
    color: view.theme.scrim
    Image {
      anchors.fill: parent
      anchors.margins: 24
      source: appRoot.previewImageUri
      fillMode: Image.PreserveAspectFit
      asynchronous: true
    }
    MouseArea { anchors.fill: parent; onClicked: appRoot.previewImageUri = "" }
    TerminalButton {
      anchors.top: parent.top
      anchors.right: parent.right
      anchors.margins: 12
      theme: view.theme
      text: "Close  Esc"
      onClicked: appRoot.previewImageUri = ""
    }
    Shortcut { sequence: "Esc"; enabled: preview.visible; onActivated: appRoot.previewImageUri = "" }
  }
}
