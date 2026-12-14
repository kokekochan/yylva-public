import QtQuick
import "ThemeTokens.js" as Tokens

Text {
  property var theme: Tokens.yylvaGreen
  property bool muted: false
  property bool small: false
  textFormat: Text.PlainText
  font.family: theme.fontFamily
  font.pixelSize: small ? theme.type.label : theme.type.body
  color: muted ? theme.muted : theme.foreground
  elide: Text.ElideRight
  verticalAlignment: Text.AlignVCenter
}
