pragma Singleton
import QtQuick

// No access to the host environment or process APIs.
QtObject {
    readonly property bool testHost: true
    readonly property var environment: ({
        HOME: "/fixture",
        XDG_CONFIG_HOME: "/fixture/config",
        XDG_STATE_HOME: "/fixture/state",
        XDG_RUNTIME_DIR: "/fixture/runtime",
        XDG_DATA_HOME: "/fixture/data",
        YYLVA_NO_AUTOSTART: "1"
    })
    property var commands: []
    property var overrides: ({})
    function env(name) { return overrides[name] ?? environment[name] ?? "" }
    function execDetached(command) { commands = commands.concat([command]) }
}
