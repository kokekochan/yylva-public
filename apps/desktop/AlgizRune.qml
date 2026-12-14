import QtQuick
import QtQuick.Shapes
import "ThemeTokens.js" as ThemeTokens

// ᛉ Algiz, yylva_'s mark: a stem with two arms at 45°, square ends, drawn in
// the requested color. The fallback stays green while the host initializes.
Item {
  id: root
  property real iconSize: 16
  property color color: ThemeTokens.yylvaGreen.accent
  // Stroke weight relative to the icon, matching Omarchy's bar glyphs.
  property real weight: 0.13
  implicitWidth: iconSize
  implicitHeight: iconSize
  width: iconSize
  height: iconSize

  readonly property real s: iconSize / 24
  readonly property real w: Math.max(1.5, iconSize * weight)

  Shape {
    anchors.fill: parent
    preferredRendererType: Shape.CurveRenderer
    ShapePath {
      strokeColor: root.color
      strokeWidth: root.w
      fillColor: "transparent"
      capStyle: ShapePath.SquareCap
      joinStyle: ShapePath.MiterJoin
      startX: 12 * root.s; startY: 5 * root.s
      PathLine { x: 12 * root.s; y: 19.5 * root.s }
    }
    ShapePath {
      strokeColor: root.color
      strokeWidth: root.w
      fillColor: "transparent"
      capStyle: ShapePath.SquareCap
      joinStyle: ShapePath.MiterJoin
      startX: 5.5 * root.s; startY: 5.5 * root.s
      PathLine { x: 12 * root.s; y: 12 * root.s }
      PathLine { x: 18.5 * root.s; y: 5.5 * root.s }
    }
  }
}
