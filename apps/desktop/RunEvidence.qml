import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import "RunRows.js" as Rows
import "ThemeTokens.js" as Tokens

ColumnLayout {
  id: evidence
  required property var snapshot
  required property var theme
  required property var workspace
  readonly property var files: snapshot.diff?.files || []
  property string path: ""
  readonly property var file: files.find(f => f.path === path) || files[0] || null
  property int page: 0
  readonly property var checks: snapshot.checks.filter(c => !snapshot.review || c.tree_hash === snapshot.review.tree_hash)
  readonly property var rows: page === 1 ? files : page === 2 ? checks : page === 3 ? snapshot.artifacts : snapshot.reviews
  spacing: Tokens.space.sm
  function reset() { path = ""; page = 0 }
  function choose(entry) {
    if (page === 1) { path = entry.path; page = 0 }
    else if (page === 4) workspace.openReview(entry.id)
    else list.expanded = list.expanded === entry.id ? "" : entry.id
  }

  RowLayout {
    Layout.fillWidth: true
    TerminalText {
      theme: evidence.theme
      text: "Changes"
      font.pixelSize: Tokens.type.subtitle
      font.bold: true
    }
    TerminalText {
      theme: evidence.theme
      visible: !!evidence.files.length
      color: evidence.theme.accent
      text: "+" + evidence.files.reduce((n, f) => n + (f.additions || 0), 0)
          + "  -" + evidence.files.reduce((n, f) => n + (f.deletions || 0), 0)
    }
    TerminalText {
      theme: evidence.theme
      small: true
      muted: true
      Layout.fillWidth: true
      horizontalAlignment: Text.AlignRight
      text: evidence.snapshot.review ? "Tree  " + evidence.snapshot.review.tree_hash.slice(0, 9) : ""
    }
  }
  Flow {
    Layout.fillWidth: true
    spacing: 4
    Repeater {
      model: ["Diff", "Files", "Checks", "Artifacts", "Reviews"]
      delegate: TerminalButton {
        required property int index
        required property string modelData
        theme: evidence.theme
        text: modelData
        horizontalPadding: 6
        selected: evidence.page === index
        flat: true
        compact: true
        onClicked: evidence.page = index
      }
    }
  }
  Rectangle { Layout.fillWidth: true; height: 1; color: evidence.theme.border }
  TerminalText {
    Layout.fillWidth: true
    theme: evidence.theme
    visible: evidence.page === 0 && !!evidence.file
    text: evidence.file?.path || ""
    elide: Text.ElideLeft
    small: true
  }
  NumberedDiff {
    Layout.fillWidth: true
    Layout.fillHeight: true
    visible: evidence.page === 0 && !!evidence.file
    file: evidence.file
    theme: evidence.theme
  }
  ListView {
    id: list
    Layout.fillWidth: true
    Layout.fillHeight: true
    property string expanded: ""
    visible: evidence.page > 0 && count > 0
    clip: true
    model: evidence.rows
    activeFocusOnTab: true
    Accessible.name: ["Diff", "Files", "Checks", "Artifacts", "Review history"][evidence.page]
    Keys.onReturnPressed: if (currentIndex >= 0) evidence.choose(model[currentIndex])
    ScrollBar.vertical: ScrollBar {}
    spacing: 4
    delegate: Rectangle {
      id: item
      required property var modelData
      required property int index
      width: list.width
      height: info.implicitHeight + 24
      color: ListView.isCurrentItem && list.activeFocus ? evidence.theme.selection :
        mouse.containsMouse ? evidence.theme.hover : evidence.theme.surface
      Accessible.name: caption.text
      Accessible.role: Accessible.ListItem
      Accessible.onPressAction: evidence.choose(modelData)
      ColumnLayout {
        id: info
        x: 10
        y: 12
        width: Math.max(0, item.width - 20)
        spacing: 6
        TerminalText {
          id: caption
          theme: evidence.theme
          Layout.fillWidth: true
          text: item.modelData.command || item.modelData.name || item.modelData.path ||
                item.modelData.title || item.modelData.id || ""
          wrapMode: Text.Wrap
        }
        TerminalText {
          theme: evidence.theme
          Layout.fillWidth: true
          small: true
          color: evidence.theme.accent
          text: [Rows.label(item.modelData.status || item.modelData.kind),
                 item.modelData.tree_hash?.slice(0, 10)].filter(Boolean).join("  ")
          visible: !!text
        }
        TerminalText {
          theme: evidence.theme
          Layout.fillWidth: true
          visible: !!text && item.modelData.id === list.expanded
          muted: true
          small: true
          wrapMode: Text.Wrap
          text: item.modelData.output || item.modelData.path || ""
        }
      }
      MouseArea {
        id: mouse
        anchors.fill: parent
        hoverEnabled: true
        onClicked: { list.currentIndex = item.index; list.forceActiveFocus(); evidence.choose(item.modelData) }
      }
    }
  }
  TerminalText {
    theme: evidence.theme
    Layout.fillWidth: true
    Layout.fillHeight: true
    muted: true
    wrapMode: Text.Wrap
    horizontalAlignment: Text.AlignHCenter
    visible: evidence.page === 0 ? !evidence.file : !evidence.rows.length
    text: evidence.page < 2 ? (evidence.snapshot.review ? "Patch unavailable" : "No review yet")
       : evidence.page === 2 ? "No checks for this tree" : evidence.page === 3 ? "No artifacts yet" : "No reviews yet"
  }
  TerminalButton {
    Layout.fillWidth: true
    theme: evidence.theme
    text: "Review changes  Alt+R"
    primary: true
    visible: !!evidence.snapshot.review
    enabled: evidence.workspace.reviewAction.enabled
    onClicked: evidence.workspace.reviewAction.trigger()
  }
}
