import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import "ThemeTokens.js" as Tokens

Rectangle {
  id: root
  property var panelRoot: null
  property var entries: []
  property bool open: false
  readonly property var theme: panelRoot ? panelRoot.tokens : Tokens.yylvaGreen
  signal closed()
  signal read()

  visible: open
  focus: open
  color: theme.scrim
  onOpenChanged: if (open) updates.forceActiveFocus()
  Keys.onEscapePressed: closed()
  MouseArea { anchors.fill: parent }

  component LabelLine: Text {
    textFormat: Text.PlainText
    font.family: root.theme.fontFamily
    font.pixelSize: Tokens.type.body
    color: root.theme.foreground
    wrapMode: Text.Wrap
  }

  Rectangle {
    anchors.centerIn: parent
    width: Math.min(parent.width - 24, 680)
    height: Math.min(parent.height - 24, 600)
    color: root.theme.background
    border.color: root.theme.accent
    ColumnLayout {
      anchors.fill: parent
      anchors.margins: Tokens.space.lg
      spacing: Tokens.space.md
      RowLayout {
        Layout.fillWidth: true
        LabelLine {
          Layout.fillWidth: true
          text: "What changed"
          font.pixelSize: Tokens.type.title
          font.bold: true
        }
        TerminalButton {
          theme: root.theme
          text: "Close  Esc"
          flat: true
          onClicked: root.closed()
        }
      }
      ListView {
        id: updates
        Layout.fillWidth: true
        Layout.fillHeight: true
        model: root.entries
        clip: true
        focus: true
        activeFocusOnTab: true
        Accessible.name: "Updates"
        spacing: Tokens.space.sm
        ScrollBar.vertical: ScrollBar {}
        LabelLine {
          anchors.centerIn: parent
          visible: !updates.count
          text: "No changes recorded yet."
          color: root.theme.muted
        }
        delegate: Rectangle {
          id: entry
          required property var modelData
          width: updates.width
          height: details.implicitHeight + 24
          color: root.theme.surface
          border.color: ListView.isCurrentItem && updates.activeFocus ? root.theme.accent : "transparent"
          ColumnLayout {
            id: details
            x: 12
            y: 12
            width: parent.width - 24
            spacing: Tokens.space.sm
            LabelLine {
              text: entry.modelData.date || ""
              visible: !!text
              color: root.theme.accent
              font.pixelSize: Tokens.type.label
            }
            LabelLine {
              Layout.fillWidth: true
              text: entry.modelData.title
              font.bold: true
            }
            Repeater {
              model: entry.modelData.changes || []
              delegate: LabelLine {
                required property string modelData
                Layout.fillWidth: true
                text: "+ " + modelData
              }
            }
            LabelLine {
              Layout.fillWidth: true
              visible: !!text
              text: (entry.modelData.files || []).join(", ")
              font.pixelSize: Tokens.type.label
              color: root.theme.muted
            }
          }
        }
      }
      TerminalButton {
        theme: root.theme
        Layout.alignment: Qt.AlignRight
        primary: true
        text: "Mark as read"
        onClicked: {
          root.read()
          root.closed()
        }
      }
    }
  }
}
