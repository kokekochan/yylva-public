import QtQuick
import QtQuick.Layouts
import QtQuick.Shapes
import qs.Commons
import qs.Ui as Ui
import "UsageLimits.js" as Limits

// One real allowance per row, including model-specific caps. Only the drawn
// arc is clamped. An overage, zero, or missing denominator stays explicit.
RowLayout {
  id: row
  required property var panel
  required property var window
  property bool stale: false
  readonly property string title: panel.format.windowDisplayTitle(window.title)
  readonly property bool capped: window.percent >= 0
  readonly property real resetMs: window.resetAt - panel.nowMs
  readonly property bool expired: window.resetAt > 0 && resetMs <= 0
  readonly property string reading: capped ? Limits.percentText(window.percent) + " used" : ""
  readonly property string amount: Limits.amountText(window)
  readonly property string countdown: !window.resetAt ? ""
    : expired ? "Past reset · refresh" : "Resets in " + panel.format.formatDuration(resetMs)
  readonly property string detail: [amount, countdown].filter(Boolean).join("  ·  ")
  readonly property string summary: [reading, detail, stale ? "Saved report" : ""].filter(Boolean).join(". ")
  readonly property color ink: expired || stale ? panel.dim : panel.accent
  spacing: Style.space(10)
  Accessible.role: capped ? Accessible.ProgressBar : Accessible.StaticText
  Accessible.name: title
  Accessible.description: summary

  HoverHandler { id: hover }
  Ui.PanelToolTip {
    visible: hover.hovered
    text: row.title + "\n" + row.summary + (row.window.resetAt
      ? "\n" + Qt.formatDateTime(new Date(row.window.resetAt), "yyyy-MM-dd hh:mm") : "")
  }

  Shape {
    id: ring
    objectName: "usageRing"
    visible: row.capped
    Layout.preferredWidth: Style.space(32)
    Layout.preferredHeight: Style.space(32)
    readonly property real thickness: Math.max(2, Style.space(4))
    readonly property real radius: Math.max(0, (Math.min(width, height) - thickness) / 2)
    readonly property real sweep: row.panel.clamp(row.window.percent, 0, 1) * 360
    Accessible.ignored: true

    ShapePath {
      strokeColor: row.panel.track
      strokeWidth: ring.thickness
      fillColor: "transparent"
      capStyle: ShapePath.FlatCap
      PathAngleArc {
        centerX: ring.width / 2; centerY: ring.height / 2
        radiusX: ring.radius; radiusY: ring.radius
        startAngle: -90; sweepAngle: 360
      }
    }
    ShapePath {
      strokeColor: row.ink
      strokeWidth: ring.thickness
      fillColor: "transparent"
      capStyle: ShapePath.FlatCap
      PathAngleArc {
        centerX: ring.width / 2; centerY: ring.height / 2
        radiusX: ring.radius; radiusY: ring.radius
        startAngle: -90; sweepAngle: ring.sweep
      }
    }
  }

  ColumnLayout {
    Layout.fillWidth: true
    Layout.minimumWidth: 0
    spacing: Style.space(3)

    RowLayout {
      Layout.fillWidth: true
      spacing: Style.space(8)
      Text {
        visible: row.capped
        text: row.reading
        textFormat: Text.PlainText
        color: row.ink
        font.family: row.panel.fontFamily
        font.pixelSize: Style.font.bodySmall
        font.bold: true
        Accessible.ignored: true
      }
      Text {
        Layout.fillWidth: true
        Layout.minimumWidth: 0
        text: row.title
        textFormat: Text.PlainText
        color: row.panel.foreground
        font.family: row.panel.fontFamily
        font.pixelSize: Style.font.bodySmall
        wrapMode: Text.Wrap
        Accessible.ignored: true
      }
    }

    Text {
      visible: text !== ""
      Layout.fillWidth: true
      Layout.minimumWidth: 0
      text: row.detail
      textFormat: Text.PlainText
      color: row.capped ? row.panel.dim : row.ink
      font.family: row.panel.fontFamily
      font.pixelSize: Style.font.caption
      wrapMode: Text.Wrap
      Accessible.ignored: true
    }
  }
}
