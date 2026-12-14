import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import "RunRows.js" as Rows
import "ThemeTokens.js" as Tokens

ListView {
  id: timeline
  required property var theme
  required property var events
  readonly property var labels: ({
    "plan.approved": "Plan approved", "run.created": "Run created",
    "run.steer": "History note", "run.approved": "Plan approved",
    "task.completed": "Task completed", "task.started": "Task started",
    "run.synthesized": "Results combined", "review.created": "Review ready"
  })

  function detail(data) {
    if (!data) return ""
    return data.message || data.title || data.phase || data.status || data.task_id ||
      data.command || data.name || data.tree_hash || data.review_id || ""
  }

  model: events
  clip: true
  activeFocusOnTab: true
  Accessible.name: "Run timeline"
  boundsBehavior: Flickable.StopAtBounds
  ScrollBar.vertical: ScrollBar {}
  onCountChanged: if (count > 0) Qt.callLater(positionViewAtEnd)
  TerminalText {
    anchors.centerIn: parent
    theme: timeline.theme
    text: "No events yet"
    muted: true
    visible: !timeline.count
  }
  delegate: Item {
    id: entry
    required property int index
    required property var modelData
    width: timeline.width
    height: Math.max(50, info.implicitHeight + 20)
    readonly property bool latest: index === timeline.count - 1
    Rectangle {
      x: 7
      width: 1
      y: entry.index ? 0 : 16
      height: (entry.latest ? 16 : entry.height) - y
      color: timeline.theme.border
    }
    Rectangle {
      x: 2
      y: 10
      width: 11
      height: 11
      color: entry.latest ? timeline.theme.accent : timeline.theme.background
      border.color: entry.latest ? timeline.theme.accent : timeline.theme.muted
    }
    ColumnLayout {
      id: info
      x: 26
      y: 8
      width: Math.max(0, parent.width - 34)
      spacing: 6
      RowLayout {
        Layout.fillWidth: true
        TerminalText {
          theme: timeline.theme
          text: timeline.labels[entry.modelData.kind] || Rows.label(entry.modelData.kind)
          color: entry.latest ? timeline.theme.accent : timeline.theme.foreground
          font.bold: true
          Layout.fillWidth: true
        }
        TerminalText {
          theme: timeline.theme
          muted: true
          small: true
          text: Rows.clock(entry.modelData.at)
        }
      }
      TerminalText {
        theme: timeline.theme
        muted: true
        small: true
        visible: !!text
        Layout.fillWidth: true
        text: timeline.detail(entry.modelData.data)
        wrapMode: Text.Wrap
      }
    }
  }
}
