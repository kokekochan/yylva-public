import QtQuick
import QtQuick.Layouts
import qs.Commons

Rectangle {
  id: card
  required property var panel
  readonly property var advisor: panel.advisor
  readonly property var report: advisor.report
  readonly property int inset: Style.space(10)
  objectName: "usageAdviceReport"
  implicitHeight: body.implicitHeight + 2 * inset
  color: panel.raised
  border.color: panel.track
  Accessible.role: Accessible.Pane
  Accessible.name: "Local usage advice"

  component Copy: Text {
    textFormat: Text.PlainText
    wrapMode: Text.Wrap
    color: card.panel.foreground
    font.family: card.panel.fontFamily
    font.pixelSize: Style.font.bodySmall
    Accessible.role: Accessible.StaticText
    Accessible.name: text
  }

  Column {
    id: body
    x: card.inset
    y: card.inset
    width: Math.max(0, card.width - 2 * card.inset)
    spacing: Style.space(8)

    GridLayout {
      width: parent.width
      columns: width < Style.space(630) ? 1 : 2
      rowSpacing: Style.space(6)

      Copy {
        Layout.fillWidth: true
        text: "Local usage advice" + (card.report ? " · " + card.advisor.checkedAt : "")
        font.bold: true
        color: card.panel.accent
        font.pixelSize: Style.font.body
      }

      Row {
        spacing: Style.space(6)
        AgentButton {
          panel: card.panel
          compact: true
          enabled: !card.advisor.busy
          kind: "adviceRefresh"
          text: card.advisor.busy ? "Analyzing…" : card.advisor.problem ? "Retry" : card.width < 440 ? "Again" : "Analyze again"
        }
        AgentButton {
          panel: card.panel
          compact: true
          visible: card.advisor.canCompare
          primary: true
          kind: "adviceCompare"
          text: card.width < 440 ? "Models…" : "Compare models…"
        }
        AgentButton {
          panel: card.panel
          compact: true
          visible: card.advisor.canDraft
          kind: "adviceDraft"
          text: card.width < 440 ? "Draft…" : "Draft question…"
        }
      }
    }

    Copy {
      objectName: "usageAdviceSummary"
      width: parent.width
      text: card.advisor.problem || (card.report ? card.report.summary : "Checking local runs and saved usage…")
      color: card.advisor.problem ? card.panel.urgent : card.panel.foreground
      Accessible.role: card.advisor.problem ? Accessible.AlertMessage : Accessible.StaticText
    }

    Repeater {
      model: card.report ? card.report.recommendations : []
      Column {
        id: suggestion
        required property int index
        required property var modelData
        objectName: "usageSuggestion." + index
        width: body.width
        spacing: Style.space(8)

        Rectangle { width: parent.width; height: 1; color: card.panel.track }

        GridLayout {
          width: parent.width
          columns: width < Style.space(720) ? 1 : 2
          columnSpacing: Style.space(20)
          rowSpacing: Style.space(4)

          Column {
            Layout.fillWidth: true
            Layout.preferredWidth: 54
            Layout.alignment: Qt.AlignTop
            spacing: Style.space(4)

            Copy {
              width: parent.width
              text: suggestion.modelData.title
              font.bold: true
              color: card.panel.accent
            }

            Copy {
              objectName: "usageEvidence." + suggestion.index
              width: parent.width
              text: suggestion.modelData.evidence
              color: card.panel.dim
            }
          }

          Copy {
            objectName: "usageAction." + suggestion.index
            Layout.fillWidth: true
            Layout.preferredWidth: 46
            Layout.alignment: Qt.AlignTop
            text: suggestion.modelData.action
          }
        }
      }
    }

    Rectangle {
      visible: !!card.report && card.report.recommendations.length > 0 && card.report.limitations.length > 0
      width: parent.width
      height: 1
      color: card.panel.track
    }

    Copy {
      objectName: "usageAdviceLimits"
      width: parent.width
      visible: text !== ""
      text: card.report ? card.report.limitations.join(" ") : ""
      color: card.panel.dim
      font.pixelSize: Style.font.caption
    }
  }
}
