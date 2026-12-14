import QtQuick
import QtTest
import Quickshell
import "plugins/yylva" as Product

TestCase {
    id: app
    name: "DesktopIntegrations"
    property string statusText
    property string errorText
    property string prompt
    readonly property bool serviceReady: true
    function sendText(text) { prompt = text }

    Product.DesktopPaths { id: paths }
    Product.DesktopIntegrations { id: integrations; paths: paths; host: app }

    function cleanup() {
        Quickshell.overrides = {}
        Quickshell.commands = []
        app.statusText = ""
        app.errorText = ""
        app.prompt = ""
    }

    function test_xdgAndExplicitPaths() {
        compare(paths.stateHome, "/fixture/state")
        compare(paths.configHome, "/fixture/config")
        compare(paths.stateDir, "/fixture/state/omarchy/agentchat")
        compare(paths.configDir, "/fixture/config/omarchy/agentchat")
        Quickshell.overrides = {
            HOME: "/custom",
            XDG_STATE_HOME: "/staging",
            YYLVA_STATE_DIR: "/desk",
            YYLVA_CONFIG_DIR: "./relative"
        }
        compare(paths.stateHome, "/staging")
        compare(paths.stateDir, "/desk")
        compare(paths.configDir, "/fixture/config/omarchy/agentchat")
        compare(paths.workspace("~"), "/custom")
        compare(paths.workspace("~/example"), "/custom/example")
        compare(paths.workspace("foo"), "/custom/foo")
        compare(paths.workspace("/workspace/demo"), "/workspace/demo")
    }

    function test_disabledPaths_data() {
        return [
            { tag: "default", env: {} },
            { tag: "relative", env: {
                YYLVA_QUOTE_FILE: "../../data",
                YYLVA_QUOTE_BOOK: "file:/books/archive.json",
                YYLVA_TERMINAL_TILER: "tiler"
            } }
        ]
    }
    function test_disabledPaths(data) {
        Quickshell.overrides = data.env
        compare(integrations.quotesEnabled, false)
        compare(integrations.tilingEnabled, false)
        compare(integrations.collection.item, null)
        integrations.newTiledTerminal(true)
        integrations.askMao("hello")
        compare(app.prompt, "")
        compare(Quickshell.commands.length, 0)
    }

    function test_enabledPaths() {
        Quickshell.overrides = {
            YYLVA_QUOTE_FILE: "/books/quotes.json",
            YYLVA_QUOTE_BOOK: "/books/archive.json",
            YYLVA_TERMINAL_TILER: "/apps/My Tiler;false"
        }
        compare(integrations.quotesEnabled, true)
        compare(integrations.tilingEnabled, true)
        const collection = integrations.collection.item
        verify(!!collection)
        compare(collection.curatedFile.path, "/books/quotes.json")
        compare(collection.bookFile.path, "/books/archive.json")
        collection.curatedFile.setText(JSON.stringify({
            quotes: [{ id: "q1", tr: { en: "one" }, source: { en: "A", year: 2020 } }]
        }))
        collection.bookFile.setText(JSON.stringify({
            chapters: [{ title: "Test", n: 1, quotes: [{ id: "b1", text: "two", source: "Archive" }] }]
        }))
        collection.curatedFile.reload()
        collection.bookFile.reload()
        compare(collection.entries.length, 2)
        integrations.askMao("")
        verify(app.statusText.includes("one"))
        compare(app.prompt, "")
        integrations.askMao("two")
        verify(app.prompt.includes("Archive"))
        integrations.newTiledTerminal(true)
        integrations.newTiledTerminal(false)
        compare(Quickshell.commands, [["/apps/My Tiler;false", "--only"], ["/apps/My Tiler;false"]])
    }
}
