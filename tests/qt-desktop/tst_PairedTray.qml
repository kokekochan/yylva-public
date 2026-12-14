import QtQuick
import QtTest
import Quickshell
import Quickshell.Io
import qs.Commons as Commons
import "plugins/yylva" as Product

// Use the two packaged panels with in-memory shell and process doubles.
Rectangle {
    id: stage
    width: 96
    height: 48
    color: "#111314"
    FileView { id: fileProbe; printErrors: false }
    Process { id: processProbe }
    Loader {
        id: host
        active: Quickshell.testHost === true && fileProbe.inMemory === true && processProbe.inMemory === true
        anchors.fill: parent
        sourceComponent: Item {
            // Load the installed entry points by URL, as the bar does. Both plugins
            // and the host module export a distinct type named Panel.
            Loader { x: 0; width: 48; height: 48; source: "plugins/yylva/Panel.qml" }
            Loader { x: 48; width: 48; height: 48; source: "plugins/yylva.agents/Panel.qml" }
        }
    }

    TestCase {
        name: "PairedTray"
        when: windowShown
        function cleanup() {
            Commons.Color.accent = "#cb1823"
            Quickshell.commands = []
        }

        function test_rightClickAndColor() {
            verify(host.active)
            compare(host.status, Loader.Ready)
            const panel = findChild(stage, "yylva")
            const agents = findChild(stage, "yylva.agents")
            verify(!!panel && !!agents)
            panel.themeMode = "yylva-green"
            const pref = findChild(agents, "agentThemePreferences")
            verify(!!pref)
            function selectTheme(mode, color) {
                panel.themeMode = mode
                pref.setText(JSON.stringify({themeMode: mode, resolvedAccent: color || ""}))
                pref.reload()
            }
            const rune = Array.from(panel.children).find(c => c instanceof Product.YylvaBarButton)
            const usage = findChild(stage, "agentsButton")
            verify(!!rune && !!usage)
            const green = "#5eea8c"
            let original
            for (const theme of ["#cb1823", "#0022ee", "#ffffff"]) {
                Commons.Color.accent = theme
                panel.themePalette = { accent: theme }
                compare(panel.tokens.accent.toString(), green)
                compare(agents.accent.toString(), green)
                Quickshell.commands = []
                compare(rune.item.children[0].color.toString(), green)
                compare(usage.item.color.toString(), green)
                verify(waitForPolish(stage.Window.window))
                stage.Window.window.update()
                verify(waitForRendering(stage))
                const shot = grabImage(stage)
                if (!original) {
                    original = shot
                    shot.save("tray.png")
                } else {
                    verify(shot.equals(original), "Theme changed the tray pixels")
                }
                selectTheme("system")
                compare(panel.tokens.accent.toString(), theme)
                compare(agents.accent.toString(), theme)
                compare(rune.item.children[0].color.toString(), theme)
                compare(usage.item.color.toString(), theme)
                verify(waitForPolish(stage.Window.window))
                stage.Window.window.update()
                verify(waitForRendering(stage))
                const changed = grabImage(stage)
                verify(!shot.equals(changed))
                if (theme === "#cb1823") changed.save("tray-system.png")
                for (const start of [0,48]) {
                    let matched = 0
                    for (let x = start; x < start + 48; x++)
                        for (let y = 0; y < 48; y++) {
                            if (changed.pixel(x,y).toString() === theme) matched++
                            verify(changed.pixel(x,y).toString() !== green)
                        }
                    verify(matched > 1, "Both icons should take the system color")
                }
                selectTheme("yylva-green")
                Quickshell.commands = []
                for (const control of [rune, usage]) {
                    compare(control.visible, true)
                    control.pressed(Qt.RightButton)
                    compare(Quickshell.commands, [["yylva", "terminal"]])
                    Quickshell.commands = []
                }
                compare(panel.opened, false)
                compare(agents.opened, false)
            }
            panel.accentCustom = "#6245bc"
            selectTheme("custom", "6245BC")
            compare(rune.item.children[0].color.toString(), "#6245bc")
            compare(usage.item.color.toString(), "#6245bc")
            selectTheme("yylva-green")
        }
    }
}
