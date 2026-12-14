import QtQuick
import qs.Commons as Commons
Rectangle {
    property var borderSpec: Commons.Border.flat(Commons.Color.accent, 1)
    border.color: borderSpec.color
    border.width: borderSpec.widths.top
    color: "#111318"
}
