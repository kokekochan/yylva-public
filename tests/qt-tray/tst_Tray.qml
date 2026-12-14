import QtQuick
import QtTest
import "widget" as Product
import "widget/ThemeTokens.js" as Tokens
import qs.Commons as Commons

Rectangle {
    id: viewport
    width: 240
    height: 88
    color: "#111318"
    Product.BarWidget { id: tray; width: 44; height: 44 }
    Product.YylvaBarButton { id: fallback; width: 44; height: 44; y: 44 }
    Product.YylvaPopup { id: popup; x: 48; width: 92; height: 88 }
    Item {
        x: 148
        width: 92
        height: 88
        Product.YylvaRim { id: rim }
    }

    TestCase {
        when: windowShown
        name: "Tray"
        function test_rightClickOnlyLaunchesYylvaTerminal() {
            let panel = findChild(tray, "stubPanel")
            let button = findChild(tray, "button")
            verify(!!panel && !!button)
            tray.close()
            button.pressed(Qt.RightButton)
            compare(panel.launches, 1)
            compare(panel.resets, 0)
            compare(tray.opened, false)
            button.pressed(Qt.LeftButton)
            compare(tray.opened, true)
            button.pressed(Qt.MiddleButton)
            compare(panel.resets, 1)
            compare(panel.launches, 1)
            tray.close()
        }

        function test_staysGreen() {
            let button = findChild(tray, "button")
            verify(!!button)
            for (let theme of ["#cb1823", "#0000ff", "#ffffff"]) {
                Commons.Color.accent = theme
                tray.open()
                tryCompare(tray, "busy", true)
                compare(button.activeColor.toString(), "#5eea8c")
                compare(button.item.children[0].color.toString(), "#5eea8c")
                compare(fallback.item.children[0].color.toString(), "#5eea8c")
                tray.close()
                tryCompare(tray, "opened", false)
                compare(button.item.children[0].color.toString(), "#5eea8c")
            }
        }

        function test_defaultAccentNeedsNoSystemTheme() {
            let red = {accent: "#cb1823", color2: "#1255dd"}
            compare(Tokens.tokens("yylva-green", red).accent, "#5eea8c")
            compare(Tokens.tokens("", red).accent, "#5eea8c")
            compare(Tokens.tokens("system", red).accent, "#cb1823")
            compare(Tokens.tokens("system", {}).accent, "#ededed")
        }

        function test_hostCannotRepaintRune() {
            fallback.activeColor = "#cb1823"
            compare(fallback.item.children[0].color.toString(), "#5eea8c")
        }

        function test_greenRims() {
            Commons.Color.accent = "#cb1823"
            for (let scale of [1, 1.5, 2]) {
                Commons.Style.scale = scale
                for (let frame of [popup, rim]) {
                    compare(frame.border.width, Math.round(2 * scale))
                    compare(frame.border.color.toString(), "#5eea8c")
                }
                compare(popup.borderSpec.gradient.enabled, false)
            }
            Commons.Style.scale = 1
        }

        function test_pixelsOnRedTheme() {
            Commons.Color.accent = "#cb1823"
            fallback.activeColor = Commons.Color.accent
            fallback.iconSize = 34
            findChild(tray, "button").iconSize = 34
            tray.open()
            tryCompare(tray, "busy", true)
            waitForRendering(viewport)
            let pixels = grabImage(viewport)
            for (let point of [[22, 22], [22, 66], [49, 40], [148, 40]])
                compare(pixels.pixel(point[0], point[1]).toString(), "#5eea8c")
            tray.close()
        }
    }
}
