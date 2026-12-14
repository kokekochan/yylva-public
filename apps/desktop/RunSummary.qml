import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import "RunRows.js" as Rows
import "Orchestrator.js" as Stats
import "ThemeTokens.js" as Tokens

ColumnLayout {
  id: summary
  required property var theme
  required property var row
  required property var snapshot
  required property var workspace
  required property bool narrow
  readonly property var run: snapshot.run
  readonly property var review: snapshot.review
  readonly property var files: snapshot.diff?.files || []
  readonly property var checks: snapshot.checks.filter(c => !review || c.tree_hash === review.tree_hash)
  readonly property var counts: Stats.statusCounts(run)
  readonly property var subject: run || row?.run
  spacing: Tokens.space.sm

  component Line: TerminalText {
    Layout.fillWidth: true
    theme: summary.theme
    wrapMode: Text.Wrap
  }
  component Pair: RowLayout {
    required property string label
    required property string value
    Layout.fillWidth: true
    spacing: 12
    Line { text: parent.label; muted: true; Layout.preferredWidth: 96; Layout.fillWidth: false; small: true }
    Line { text: parent.value; horizontalAlignment: Text.AlignRight; small: true }
  }
  component Rule: Rectangle {
    Layout.fillWidth: true
    Layout.topMargin: 8
    Layout.bottomMargin: 8
    color: summary.theme.border
    height: 1
  }
  RowLayout {
    Layout.fillWidth: true
    Line {
      text: row?.reason || "Run details"
      color: summary.theme.accent
      font.bold: true
    }
    TerminalButton {
      theme: summary.theme
      visible: summary.narrow
      flat: true
      compact: true
      text: "Back  Esc"
      onClicked: summary.workspace.preview = false
    }
  }
  ScrollView {
    id: scroll
    clip: true
    Layout.fillWidth: true
    Layout.fillHeight: true
    contentWidth: availableWidth
    contentHeight: body.implicitHeight
    ColumnLayout {
      id: body
      width: scroll.availableWidth
      spacing: 12
      Line {
        text: summary.row?.title || "Choose an item"
        font.pixelSize: Tokens.type.title
        font.bold: true
        Layout.topMargin: 8
      }
      Line {
        text: [summary.subject?.mode, summary.row?.id ? "#" + summary.row.id : "",
          Rows.ago(summary.row?.time, workspace.inbox.clock)].filter(Boolean).join("  ·  ")
        muted: true
        small: true
      }
      Line {
        visible: !!text
        text: summary.row?.item?.body || summary.run?.error || summary.run?.result || summary.run?.plan?.notes || ""
        lineHeight: 1.25
      }
      Line {
        visible: !!text
        text: summary.snapshot.error || (summary.snapshot.missing.length ? "Unavailable  " + summary.snapshot.missing.join(", ") : "")
        color: summary.theme.danger
      }
      Rule { visible: !!summary.subject }
      Pair {
        label: "Project"
        visible: !!summary.subject
        value: Rows.project(summary.subject?.workspace)
      }
      Pair {
        label: "Status"
        visible: !!summary.subject
        value: Rows.label(summary.subject?.status)
      }
      Pair {
        visible: !!summary.run?.tasks?.length
        label: "Tasks"
        value: summary.counts.done + " / " + (summary.run?.tasks?.length || 0) + " complete"
      }
      Pair {
        visible: !!summary.review
        label: "Review tree"
        value: (summary.review?.tree_hash || "").slice(0, 10)
      }
      Pair {
        visible: !!summary.files.length
        label: "Changes"
        value: summary.files.length + " files   +" + summary.files.reduce((n, f) => n + (f.additions || 0), 0) +
          " -" + summary.files.reduce((n, f) => n + (f.deletions || 0), 0)
      }
      Pair {
        visible: !!summary.checks.length
        label: "Checks"
        value: summary.checks.filter(c => c.status === "passed").length + " / " + summary.checks.length + " passed"
      }
      Rule { visible: !!summary.row?.item }
      Flow {
        Layout.fillWidth: true
        visible: !!summary.row?.item
        spacing: 4
        Repeater {
          model: summary.workspace.attentionActions
          delegate: PatchButton {
            required property var modelData
            theme: summary.theme
            command: modelData
            visible: command.enabled
          }
        }
      }
    }
  }
  TerminalButton {
    theme: summary.theme
    Layout.fillWidth: true
    visible: !!summary.review
    enabled: summary.workspace.reviewAction.enabled
    text: "Review changes  Alt+R"
    primary: true
    onClicked: summary.workspace.reviewAction.trigger()
  }
  TerminalButton {
    theme: summary.theme
    Layout.fillWidth: true
    visible: !!summary.row?.id
    text: "Open run  ↵"
    tooltipText: "Open run  Enter"
    primary: !summary.review
    onClicked: summary.workspace.openRow(summary.row)
  }
}
