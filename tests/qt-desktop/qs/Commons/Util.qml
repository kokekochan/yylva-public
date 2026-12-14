pragma Singleton
import QtQuick
import Quickshell

QtObject {
    function execArgv(argv) { Quickshell.execDetached(argv) }
    function shellQuote(arg) { return String(arg) }
    function luminance(color) { return color.r * .2126 + color.g * .7152 + color.b * .0722 }
}
