import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import "ThemeTokens.js" as Tokens
import "RunRows.js" as Rows
import "ReviewData.js" as ReviewData

Item {
  id: root
  objectName: "reviewView"
  required property var client
  required property string reviewId
  property string runId: ""
  property var theme: Tokens.yylvaGreen
  property color accent: theme.accent
  property bool shortcutsEnabled: true
  signal closeRequested()
  signal changed()

  readonly property alias review: session.review
  readonly property alias ready: session.ready
  readonly property alias busy: session.busy
  readonly property alias errorText: session.errorText
  readonly property bool narrow: width < 728
  readonly property var actions: pending ? confirm.actions
    : [back, reload, proof, notes, approve, request, apply, undo, decline]
      .concat(tab === "diff" ? browser.actions : (tab === "comments" ? [post] : []))
  property string tab: "diff"
  property string pending: ""
  property var draftTarget: null

  function focusFirst() {
    if (!visible || pending || !shortcutsEnabled) return
    if (!ready) refreshButton.forceActiveFocus(Qt.ShortcutFocusReason)
    else if (tab === "diff") browser.focusFirst()
    else if (tab === "comments" && editor.enabled) editor.forceActiveFocus(Qt.ShortcutFocusReason)
    else detailList.forceActiveFocus(Qt.ShortcutFocusReason)
  }

  function toggleTab(name) {
    tab = tab === name ? "diff" : name
    if (tab === "comments" && !editor.text.trim()) {
      draftTarget = browser.validSelection
        ? { path: browser.selectedPath, line: browser.selectedLine, tree: review.tree_hash } : null
    }
    Qt.callLater(focusFirst)
  }

  ReviewSession {
    id: session
    active: root.visible
    client: root.client
    reviewId: root.reviewId
    runId: root.runId
    onInvalidated: {
      root.pending = ""
      root.tab = "diff"
      browser.selectedPath = ""
    }
    onInspected: {
      if (root.draftTarget && root.draftTarget.tree !== session.review.tree_hash) {
        editor.clear()
        root.draftTarget = null
      }
      browser.selectedPath = session.diff.files[0].path
      browser.fileCollapsed = false
      if (root.activeFocus) Qt.callLater(root.focusFirst)
    }
    onChanged: {
      editor.clear()
      root.draftTarget = null
      root.changed()
    }
  }

  onReviewIdChanged: {
    editor.clear()
    draftTarget = null
    browser.filterText = ""
    browser.collapsedFolders = Object.create(null)
  }
  // A fresh inspection always opens with the entire patch available. Do
  // not carry a hidden selection across closing and reopening this view.
  onVisibleChanged: if (!visible) {
    browser.filterText = ""
    browser.collapsedFolders = Object.create(null)
  }

  component Command: ViewAction {
    listen: root.shortcutsEnabled && root.enabled && root.visible && !root.pending
  }
  component Decision: Command {
    required property string decision
    objectName: "review." + decision
    enabled: session.can(decision)
    text: ReviewData.title(decision)
    onTriggered: root.pending = decision
  }

  Command {
    id: back
    objectName: "review.back"
    text: "Back to run"
    shortcut: "Alt+Backspace"
    onTriggered: root.closeRequested()
  }
  Command {
    id: reload
    objectName: "review.refresh"
    text: "Refresh review"
    shortcut: "F5"
    enabled: !session.busy
    onTriggered: session.refresh()
  }
  Command {
    id: notes
    objectName: "review.comments"
    text: root.tab === "comments" ? "Back to diff" : "Review comments"
    shortcut: "Alt+C"
    enabled: session.ready && !session.busy
    onTriggered: root.toggleTab("comments")
  }
  Command {
    id: proof
    objectName: "review.checks"
    text: root.tab === "checks" ? "Back to diff" : "Checks for this tree"
    shortcut: "Alt+K"
    enabled: session.ready && !session.busy
    onTriggered: root.toggleTab("checks")
  }
  Command {
    id: post
    objectName: "review.comment"
    text: "Post comment"
    shortcut: "Ctrl+Return"
    enabled: root.tab === "comments" && session.can("comment")
      && !!root.draftTarget && !!editor.text.trim()
    onTriggered: {
      session.submit("comment", { path: root.draftTarget.path, line: root.draftTarget.line, body: editor.text.trim() })
    }
  }
  Decision { id: approve; decision: "approve"; shortcut: "Alt+A" }
  Decision { id: request; decision: "request"; shortcut: "Alt+X" }
  Decision { id: apply; decision: "apply"; shortcut: "Ctrl+Alt+A" }
  Decision { id: undo; decision: "undo"; shortcut: "Ctrl+Alt+U" }
  Decision { id: decline; decision: "decline"; shortcut: "Alt+D" }

  component Tool: PatchButton {
    theme: root.theme
    accent: root.accent
    Accessible.name: command.text
  }
  component Caption: TerminalText {
    theme: root.theme
    small: true
  }

  ColumnLayout {
    anchors.fill: parent
    spacing: 8
    enabled: !root.pending
    GridLayout {
      Layout.fillWidth: true
      columns: root.narrow ? 1 : 2
      rowSpacing: 4
      columnSpacing: 8
      RowLayout {
        Layout.fillWidth: true
        spacing: 8
        Tool { objectName: "reviewBack"; command: back; text: "‹ Run"; flat: true }
        TerminalText {
          objectName: "reviewTitle"
          Layout.fillWidth: true
          theme: root.theme
          text: root.review?.title || "Review"
          font.bold: true
          font.pixelSize: root.theme.type.subtitle
        }
        Caption {
          visible: session.ready
          text: Rows.label(root.review?.status)
          color: root.accent
        }
        Tool { id: refreshButton; command: reload; text: root.narrow ? "F5" : "Refresh" }
      }
      RowLayout {
        visible: session.ready
        Layout.fillWidth: root.narrow
        spacing: 4
        Tool {
          command: decline
          text: "Decline"
          flat: true
          visible: ReviewData.available(root.review?.status, "decline")
        }
        Item { Layout.fillWidth: true; visible: root.narrow }
        Tool {
          objectName: "reviewRequest"
          command: request
          text: "Request changes"
          visible: ReviewData.available(root.review?.status, "request")
        }
        Tool {
          objectName: "reviewApprove"
          command: approve
          text: "Approve"
          primary: true
          visible: ReviewData.available(root.review?.status, "approve")
        }
        Tool {
          objectName: "reviewApply"
          command: apply
          text: "Apply"
          primary: true
          visible: root.review?.status === "approved"
        }
        Tool {
          objectName: "reviewUndo"
          command: undo
          text: "Undo"
          visible: root.review?.status === "applied"
        }
      }
    }

    RowLayout {
      Layout.fillWidth: true
      visible: session.ready
      spacing: 8
      Caption {
        objectName: "reviewSummary"
        Layout.fillWidth: true
        text: "Tree " + (root.review?.tree_hash || "").slice(0, 10)
          + (root.narrow ? "" : "    " + browser.summary)
        color: root.accent
      }
      Caption {
        visible: !root.narrow && root.width >= 880 && root.review?.status === "open"
        text: "Approval leaves the checkout unchanged."
        muted: true
      }
      Tool {
        objectName: "reviewChecks"
        command: proof
        text: root.tab === "checks" ? "‹ Diff" : root.narrow ? "Checks" : session.checkSummary
        selected: root.tab === "checks"
      }
      Tool {
        objectName: "reviewComments"
        command: notes
        text: root.tab === "comments" ? "‹ Diff" : "Comments " + (root.review?.comments.length || 0)
        selected: root.tab === "comments"
      }
    }

    DiffBrowser {
      id: browser
      Layout.fillWidth: true
      Layout.fillHeight: true
      visible: session.ready && root.tab === "diff"
      scope: "review"
      theme: root.theme
      accent: root.accent
      shortcutsEnabled: root.shortcutsEnabled
      diffFiles: session.diff?.files || []
    }

    ColumnLayout {
      Layout.fillWidth: true
      Layout.fillHeight: true
      visible: session.ready && root.tab !== "diff"
      spacing: 8

      Caption {
        Layout.fillWidth: true
        text: root.tab === "checks" ? session.checkSummary : "Review comments"
        font.bold: true
      }
      ListView {
        id: detailList
        objectName: "reviewDetails"
        Layout.fillWidth: true
        Layout.fillHeight: true
        activeFocusOnTab: true
        clip: true
        spacing: 4
        model: root.tab === "checks" ? session.checks : root.tab === "comments" ? (root.review?.comments || []) : []
        boundsBehavior: Flickable.StopAtBounds
        ScrollBar.vertical: ScrollBar {}
        Caption {
          visible: !detailList.count
          anchors.centerIn: parent
          text: root.tab === "checks" ? session.checkSummary : "No comments yet"
          muted: true
        }
        delegate: Rectangle {
          id: detail
          required property var modelData
          readonly property bool comment: root.tab === "comments"
          width: detailList.width
          height: entry.implicitHeight + 20
          color: root.theme.surface
          border.color: detailList.activeFocus && ListView.isCurrentItem ? root.accent : root.theme.border
          Accessible.role: Accessible.ListItem
          Accessible.name: targetText.text + " " + bodyText.text
          Column {
            id: entry
            x: 8
            y: 8
            width: parent.width - 24
            spacing: 4
            Caption {
              id: targetText
              width: parent.width
              text: detail.comment ? detail.modelData.path + (detail.modelData.line ? ":" + detail.modelData.line : "")
                : Rows.label(detail.modelData.status)
              elide: Text.ElideMiddle
              color: root.accent
            }
            TerminalText {
              id: bodyText
              theme: root.theme
              width: parent.width
              text: (detail.comment ? detail.modelData.body : detail.modelData.command) || ""
              wrapMode: Text.Wrap
              elide: Text.ElideNone
            }
          }
        }
      }
      Caption {
        Layout.fillWidth: true
        visible: root.tab === "comments" && ReviewData.available(root.review?.status, "comment")
        text: root.draftTarget
          ? "Comment on " + root.draftTarget.path + (root.draftTarget.line ? ":" + root.draftTarget.line : "")
          : "Select a file in the diff to comment"
        elide: Text.ElideMiddle
        color: root.accent
      }
      RowLayout {
        Layout.fillWidth: true
        visible: root.tab === "comments" && ReviewData.available(root.review?.status, "comment")
        TerminalField {
          id: editor
          objectName: "reviewEditor"
          Layout.fillWidth: true
          Layout.minimumWidth: 48
          theme: root.theme
          accent: root.accent
          enabled: !!root.draftTarget && !session.busy
          placeholderText: "Add a comment"
        }
        Tool { command: post; text: "Post"; primary: true }
      }
    }

    Item {
      Layout.fillWidth: true
      Layout.fillHeight: true
      visible: !session.ready
      Caption {
        anchors.centerIn: parent
        text: session.busy ? "Loading…" : "Review unavailable"
        muted: true
      }
    }
    Caption {
      Layout.fillWidth: true
      visible: session.busy || !!session.errorText
      text: session.phase || session.errorText
      color: root.theme.foreground
      wrapMode: Text.Wrap
      maximumLineCount: 3
    }
  }

  PatchConfirm {
    id: confirm
    visible: !!root.pending
    theme: root.theme
    accent: root.accent
    shortcutsEnabled: root.shortcutsEnabled
    title: ReviewData.title(root.pending)
    message: !root.review ? "" : ReviewData.consequence(root.pending)
      + "\n\nRun    " + root.review.run_id + "\nTree   " + root.review.tree_hash
      + "\n" + session.checkSummary
    onCancelled: { root.pending = ""; root.focusFirst() }
    onConfirmed: {
      var decision = root.pending
      root.pending = ""
      session.submit(decision)
      root.focusFirst()
    }
  }
}
