import QtQuick
import qs.Ui
import "ThemeTokens.js" as ThemeTokens

// The shell can restyle a button while a panel opens, closes or gets focus.
// Paint the actual shape with the identity color in both widget entry points.
BarIconButton {
  id: button
  active: true
  property color markColor: ThemeTokens.yylvaGreen.accent
  activeColor: markColor
  iconComponent: Component {
    Item {
      AlgizRune {
        anchors.centerIn: parent
        iconSize: button.iconSize
        color: button.markColor
      }
    }
  }
}
