import QtQuick
import QtQuick.Layouts
import qs.Commons
import qs.Commons as Commons
import qs.Ui as Ui

// Render each reported ledger. Without a monthly cap, keep the day-by-day
// series instead of implying a spending limit.
RowLayout {
  id: ledger
  required property var panel
  required property var provider
  required property bool showBalance
  readonly property var balance: showBalance && provider ? provider.balance : null
  readonly property var spend: !showBalance && provider ? provider.spend : null
  readonly property string amount: balance ? panel.format.balanceValueText(balance) : panel.format.spendValueText(spend)
  readonly property bool capped: !!spend && spend.cap > 0
  readonly property real fraction: balance
    ? balance.funded > 0 ? balance.remaining / balance.funded : -1
    : capped ? spend.amount / spend.cap : -1
  readonly property bool alarming: balance ? panel.format.balanceAlarming(balance) : panel.format.spendAlarming(spend)
  visible: !!balance || !!spend
  spacing: Style.space(8)

  Text {
    id: caption
    Layout.preferredWidth: ledger.width * ledger.panel.labelColumnRatio
    textFormat: Text.PlainText
    text: ledger.balance ? Commons.I18n.t("agents.balance")
      : ledger.capped ? Commons.I18n.t("agents.spendThisMonth")
      : graph.days.length === 30 ? Commons.I18n.t("agents.spendLast30Days") : "Spend"
    color: ledger.panel.dim
    font.family: ledger.panel.fontFamily
    font.pixelSize: Style.font.bodySmall
    elide: Text.ElideRight
  }

  Item {
    id: graph
    Layout.fillWidth: true
    implicitHeight: caption.implicitHeight
    readonly property var days: !ledger.balance && !ledger.capped && ledger.spend ? ledger.spend.days : []
    readonly property real gap: Math.min(Style.space(2), width / Math.max(1, days.length * 3))
    readonly property real busiest: Math.max.apply(null, days.concat([0]))
    readonly property real hoverX: LayoutMirroring.enabled ? width - hover.point.position.x : hover.point.position.x
    readonly property int hoveredDay: {
      if (!hover.hovered || width <= 0 || !days.length) return -1
      var index = ledger.panel.clamp(Math.floor(hoverX / width * days.length), 0, days.length - 1)
      return days[index] >= 0 ? index : -1
    }

    UsageMeter {
      width: parent.width
      anchors.verticalCenter: parent.verticalCenter
      visible: ledger.fraction >= 0
      panel: ledger.panel
      label: caption.text
      Accessible.description: ledger.amount
      value: ledger.fraction
      alarming: ledger.alarming
    }

    Row {
      anchors.fill: parent
      spacing: graph.gap
      Repeater {
        model: graph.days.length
        Rectangle {
          required property int index
          objectName: "agentSpendBar." + index
          readonly property real cost: graph.days[index]
          // Row drops invisible children. Reserve each missing day's slot.
          opacity: cost >= 0 ? 1 : 0
          Accessible.ignored: cost < 0
          width: Math.max(0, (graph.width - graph.gap * (graph.days.length - 1)) / graph.days.length)
          height: Math.max(Style.space(2), graph.busiest > 0 ? cost / graph.busiest * graph.height : 0)
          anchors.bottom: parent.bottom
          color: index === graph.hoveredDay ? ledger.panel.urgent : cost > 0 ? ledger.panel.accent : ledger.panel.track
        }
      }
    }

    HoverHandler { id: hover }
    Ui.PanelToolTip {
      visible: graph.hoveredDay >= 0
      text: visible ? ledger.panel.format.spendDayText(ledger.spend, ledger.provider.recentDays, graph.hoveredDay) : ""
    }
  }

  Text {
    Layout.maximumWidth: ledger.width * 0.6
    textFormat: Text.PlainText
    horizontalAlignment: Text.AlignRight
    text: ledger.amount
    color: ledger.alarming ? ledger.panel.urgent : ledger.panel.accent
    font.family: ledger.panel.fontFamily
    font.pixelSize: Style.font.bodySmall
    wrapMode: Text.Wrap
  }
}
