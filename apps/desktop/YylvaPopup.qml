import QtQuick
import qs.Commons
import qs.Ui
import "ThemeTokens.js" as ThemeTokens

// Override the shell's border specification, including any theme gradient.
// KeyboardPanel owns the frame geometry, padding and hit testing.
KeyboardPanel {
  property color rimColor: ThemeTokens.yylvaGreen.accent
  borderSpec: Border.flat(rimColor, Math.max(1, Style.space(2)))
}
