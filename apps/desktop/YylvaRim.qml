import QtQuick
import qs.Commons
import "ThemeTokens.js" as ThemeTokens

// FloatingWindow has no KeyboardPanel frame, including in development builds.
Rectangle {
  anchors.fill: parent
  color: "transparent"
  property color rimColor: ThemeTokens.yylvaGreen.accent
  border.color: rimColor
  border.width: Math.max(1, Style.space(2))
}
