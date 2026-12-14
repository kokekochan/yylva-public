import QtQuick
import qs.Commons

// Single-line text that stays put until it is hovered or selected, then
// scrolls like a terminal ticker when it is too long for its slot.
Item {
  id: root

  property string text: ""
  property color color: Commons.Color.foreground
  property string fontFamily: ""
  property real pixelSize: 14
  property bool bold: false
  property bool active: false

  implicitHeight: label.implicitHeight
  clip: true

  readonly property bool canScroll: root.active
    && label.implicitWidth > root.width
    && Style.duration(1000) > 0

  onCanScrollChanged: if (!canScroll) label.x = 0

  Text {
    id: label
    textFormat: Text.PlainText
    text: root.text
    color: root.color
    font.family: root.fontFamily
    font.pixelSize: root.pixelSize
    font.bold: root.bold
    y: Math.max(0, Math.round((root.height - label.implicitHeight) / 2))
  }

  SequentialAnimation {
    running: root.canScroll
    loops: Animation.Infinite

    PauseAnimation { duration: 900 }
    NumberAnimation {
      target: label
      property: "x"
      from: 0
      to: -Math.max(0, label.implicitWidth - root.width + 12)
      duration: Math.max(1200, (label.implicitWidth - root.width + 12) * 35)
      easing.type: Easing.Linear
    }
    PauseAnimation { duration: 900 }
    NumberAnimation {
      target: label
      property: "x"
      to: 0
      duration: 250
      easing.type: Easing.OutCubic
    }
  }
}