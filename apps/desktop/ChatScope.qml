import QtQuick

// New-chat presentation only. The daemon canonicalizes paths and enforces
// workspace, device and Plan permissions, including for aliases and symlinks.
QtObject {
  required property string workspace
  required property string home
  required property string device
  property string selectedAgent: ""

  function clean(path) {
    if (!path || path[0] !== "/") return ""
    return "/" + path.split("/").filter(function(p) { return p && p !== "." }).join("/")
  }

  readonly property bool atHome: clean(home) !== "" && clean(workspace) === clean(home)
  readonly property string agent: atHome ? (device === "local" ? "plan" : "") : selectedAgent
  readonly property string blocked: atHome && device !== "local"
    ? "Choose a project with /workspace PATH for remote chat. Home allows local Plan only." : ""
  readonly property string hint: blocked || (atHome ? "Home · read-only Plan   /workspace PATH for project work" : "")

  function selectAgent(value) {
    if (blocked) return blocked
    if (atHome && value !== "plan")
      return "Home is read-only. Choose a project with /workspace PATH before switching agents."
    selectedAgent = value
    return ""
  }

  function reset() { selectedAgent = "" }
  onDeviceChanged: reset()
  onWorkspaceChanged: reset()
}
