import QtQuick
import QtCore
import Quickshell

// Keep desktop preferences where existing installations put them. The
// development wrapper sets its own XDG roots, which Qt honors as well.
QtObject {
  readonly property string home: configured("HOME") || location(StandardPaths.HomeLocation)
  readonly property string stateHome: configured("XDG_STATE_HOME") || location(StandardPaths.GenericStateLocation)
  readonly property string configHome: configured("XDG_CONFIG_HOME") || location(StandardPaths.GenericConfigLocation)
  readonly property string stateDir: configured("YYLVA_STATE_DIR") || stateHome + "/omarchy/agentchat"
  readonly property string configDir: configured("YYLVA_CONFIG_DIR") || configHome + "/omarchy/agentchat"

  function location(kind) {
    var url = StandardPaths.writableLocation(kind)
    return decodeURIComponent(url.toString().replace(/^file:\/\//, ""))
  }

  // Never interpret a relative value against the shell's working directory.
  function configured(key) {
    var path = String(Quickshell.env(key) || "")
    return path.charAt(0) === "/" && path.length > 1 ? path : ""
  }

  function workspace(input) {
    var value = String(input || "").trim()
    if (value === "" || value === "~") return home
    if (value[0] === "~" && value[1] === "/") return home + value.substring(1)
    return value[0] === "/" ? value : home + "/" + value
  }
}
