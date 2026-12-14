import QtQuick
import qs.Commons

// Linear progress for installations and spending. Quotas use UsageLimit.
Item {
  id: meter
  required property var panel
  property real value: -1
  property bool alarming: false
  property string label: "Usage"

  implicitHeight: Style.space(6)
  Accessible.role: Accessible.ProgressBar
  Accessible.name: label
  Accessible.description: value >= 0 ? Math.round(value * 100) + "% used" : ""

  Rectangle {
    anchors.fill: parent
    color: meter.panel.track
  }

  Rectangle {
    height: parent.height
    width: parent.width * meter.panel.clamp(meter.value, 0, 1)
    color: meter.alarming ? meter.panel.urgent : meter.panel.accent
    Behavior on width {
      NumberAnimation { duration: Style.duration(120); easing.type: Easing.OutCubic }
    }
  }
}
