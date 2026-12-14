import QtQuick
import qs.Commons

// Progress while a model is being downloaded, started or stopped.
Item {
  required property var panel
  id: meterRow
  property var meter: null
  property real topPadding: 0
  readonly property bool failed: !!meter && meter.failed === true
  // A failed step has no measure of its own, only its reason.
  readonly property bool barless: !meter || failed || meter.value < 0
  readonly property bool titled: !!meter && String(meter.title || "") !== ""
  readonly property bool hasRate: meterRate.text !== ""
  implicitHeight: Math.max(titled ? meterTitle.implicitHeight : 0, meterRate.implicitHeight, meterBar.implicitHeight) + topPadding

  Text {
    id: meterTitle
    visible: meterRow.titled
    width: meterRow.barless ? parent.width : parent.width * meterRow.panel.labelColumnRatio
    anchors.bottom: parent.bottom
    textFormat: Text.PlainText
    text: meterRow.meter ? meterRow.meter.title : ""
    color: meterRow.failed ? meterRow.panel.urgent : meterRow.panel.foreground
    font.family: meterRow.panel.fontFamily
    font.pixelSize: Style.font.bodySmall
    wrapMode: meterRow.failed ? Text.Wrap : Text.NoWrap
    elide: meterRow.failed ? Text.ElideNone : Text.ElideRight
  }

  UsageMeter {
    panel: meterRow.panel
    label: meterRow.titled ? meterTitle.text : "Download"
    id: meterBar
    visible: !meterRow.barless
    anchors.left: meterRow.titled ? meterTitle.right : parent.left
    anchors.right: meterRow.hasRate ? meterRate.left : parent.right
    anchors.rightMargin: meterRow.hasRate ? (meterRow.titled ? Style.space(12) : Style.space(8)) : 0
    anchors.verticalCenter: meterRow.titled ? meterTitle.verticalCenter : meterRate.verticalCenter
    value: meterRow.meter ? meterRow.meter.value : 0
  }

  Text {
    id: meterRate
    anchors.right: parent.right
    anchors.bottom: parent.bottom
    textFormat: Text.PlainText
    horizontalAlignment: Text.AlignRight
    text: meterRow.meter && !meterRow.failed ? meterRow.meter.rate : ""
    color: meterRow.panel.dim
    font.family: meterRow.panel.fontFamily
    font.pixelSize: meterRow.titled ? Style.font.bodySmall : Style.font.caption
  }
}
