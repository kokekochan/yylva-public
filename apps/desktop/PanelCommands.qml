import QtQuick
import Quickshell
import "Commands.js" as Commands
import "Slash.js" as Slash

// Command dispatch shared by the palette, slash commands and IPC.
QtObject {
  id: logic
  required property var root
  property string completing: ""

  function completeSlash(partial) {
    const name = partial.toLowerCase()
    logic.openPalette("commands", Slash.aliases[name] || name)
    logic.completing = "/" + partial
  }

  function commandInChat(id) {
    if (id === "chat.setup") return false
    var group = String(id || "").split(".")[0]
    return ["manager", "git", "orchestrator", "view", "theme", "changelog", "terminal", "system", "help"]
      .indexOf(group) === -1
  }

  function runSlashCommand(text) {
    var body = String(text || "").trim()
    var parts = body.slice(1).split(/\s+/)
    var name = parts.shift().toLowerCase()
    var args = parts.join(" ")

    if (body === "/") return logic.openPalette("commands", "")
    root.preferences.pushHistory(body)

    if (name === "runs" && args) return root.showRun(args)
    if (name === "inbox" || name === "runs") {
      root.showInbox()
      if (root.panelContent) {
        if (name === "runs") root.panelContent.showRuns()
        else root.panelContent.showInbox()
      }
      return
    }
    if (name === "run") return root.showRun(args)
    if (name === "review") {
      if (!args) return root.panelContent ? root.panelContent.showRuns() : root.showInbox()
      // The daemon creates run-… IDs. Keep existing direct review IDs working.
      if (!args.startsWith("run-")) return root.showReview(args)
      root.showRun(args)
      if (root.panelContent) root.panelContent.reviewRun(args)
      return
    }
    if (name === "chat") return root.showChat()
    if (root.managerView !== "chat" && logic.commandInChat(Slash.aliases[name] || name)) root.showChat()

    if (name === "mao") {
      root.askMao(args)
      return
    }
    if (name === "model" && args !== "") {
      root.selectModelByName(args)
      return
    }
    if (name === "preset" && args !== "") {
      root.setPreset(args)
      return
    }
    if (name === "snippet" && args !== "") {
      root.insertSnippet(args)
      return
    }
    if (name === "orchestrate" || name === "swarm" || name === "boost" || name === "plan" || name === "goal") {
      var orchestratorMode = name === "swarm" || name === "goal" ? "team" : name === "boost" ? "boost" : name === "plan" ? "plan" : ""
      if (name === "swarm") root.orchestratorConcurrency = 3
      root.openOrchestrator(orchestratorMode, args)
      return
    }
    if (name === "agent") {
      if (args !== "") root.setAgent(args)
      else logic.openPalette("agents", "")
      return
    }
    if (name === "skill") {
      if (args !== "") root.activateSkill(args)
      else logic.openPalette("skills", "")
      return
    }
    if ((name === "sh" || name === "shell") && args !== "") {
      root.runShellCommand(args)
      return
    }
    if (name === "worktree") {
      if (args === "" || args === "list") root.showWorktrees()
      else if (args === "refresh") root.refreshWorktrees()
      else if (args.indexOf("delete ") === 0) root.deleteWorktree(args.substring(7))
      else root.createWorktree(args)
      return
    }
    if (name === "mcp" && args !== "") {
      var mcpParts = args.split(/\s+/)
      var mcpAction = mcpParts.shift()
      if (mcpAction === "connect") root.mcpConnect(mcpParts.join(" "))
      else if (mcpAction === "disconnect") root.mcpDisconnect(mcpParts.join(" "))
      else if (mcpAction === "add") {
        var mcpName = mcpParts.shift()
        root.mcpAdd(mcpName, mcpParts.join(" "))
      } else if (mcpAction === "remove") root.mcpRemove(mcpParts.join(" "))
      else if (mcpAction === "auth") root.mcpAuth(mcpParts.join(" "))
      else root.showMcp()
      return
    }
    if (name === "plugin" && args !== "") {
      var pluginParts = args.split(/\s+/)
      if (pluginParts.shift() === "update") root.updatePlugins(pluginParts.join(" "))
      else root.showPlugins()
      return
    }
    if (name === "service" && args !== "") {
      if (args.trim() === "reload") root.reloadService()
      else if (args.trim() === "restart") root.serviceRestart()
      else if (args.trim() === "pair") root.servicePair()
      else root.showService()
      return
    }
    if (name === "auth") {
      var authParts = args.split(/\s+/)
      var authAction = authParts.shift()
      if (authAction === "login") root.authLogin()
      else if (authAction === "logout") root.logoutCredential(authParts.join(" "))
      else if (authAction === "switch") root.switchCredential(authParts.join(" "))
      else if (authAction === "list") root.showCredentials()
      else root.showIntegrations()
      return
    }
    if (name === "allow") {
      root.replyPermission("once")
      return
    }
    if (name === "deny") {
      root.replyPermission("reject")
      return
    }

    if (name === "devices") {
      root.showDevices()
      return
    }
    if (name === "device") {
      if (args !== "") root.useDevice(args)
      else root.showDevices()
      return
    }
    if (name === "device-add") {
      root.addDevice(args)
      return
    }
    if (name === "device-remove") {
      root.removeDevice(args)
      return
    }
    if (name === "remote-harness") {
      root.configureRemoteHarness(args)
      return
    }
    if (name === "sync") {
      root.syncNow()
      return
    }

    var resolved = Slash.aliases[name] || name
    var commands = Commands.all(root)
    for (var i = 0; i < commands.length; i++) {
      var cmd = commands[i]
      var segments = cmd.id.split(".")
      if (cmd.id === resolved || (!Slash.aliases[name] && segments.indexOf(name) >= 0)) {
        cmd.run(root, args)
        return
      }
    }
    if (root.preferences.isSensitiveHistory(body)) {
      root.errorText = "Unsupported local command"
      return
    }
    var openCommands = root.openCodeCommands || []
    for (var oc = 0; oc < openCommands.length; oc++) {
      var openCommand = openCommands[oc]
      if (!openCommand || typeof openCommand.name !== "string") continue
      if (openCommand.name.toLowerCase() === name) {
        root.workspace.runOpenCodeCommand(openCommand.name, args)
        return
      }
    }
    root.errorText = "Unknown command: /" + name
  }

  function openPalette(mode, query) {
    logic.completing = ""
    root.paletteMode = mode || "all"
    if (!root.opened) root.open()
    root.ensureContent()
    root.paletteOpen = true
    Qt.callLater(function() {
      if (root.paletteOpen && root.panelContent && root.panelContent.palette)
        root.panelContent.palette.open(root.paletteMode, query || "")
    })
  }

  function runPaletteItem(item) {
    root.paletteOpen = false
    if (!item) return
    var input = root.panelContent && root.panelContent.input ? root.panelContent.input : null
    var fromSlash = logic.completing && root.managerView === "chat" && input && input.text === logic.completing
    logic.completing = ""
    if (fromSlash && ["history", "snippet", "file"].indexOf(item.kind) < 0) root.clearInput()
    if (item.kind !== "command" || logic.commandInChat(item.id)) root.showChat()
    if (item.kind === "history" || item.kind === "snippet") {
      root.setInputText(item.value)
      if (root.panelContent && root.panelContent.input) root.panelContent.input.forceActiveFocus()
    } else if (item.kind === "model") {
      root.selectModel(item.value)
    } else if (item.kind === "chat") {
      root.openSession(item.value)
    } else if (item.kind === "agent") {
      root.setAgent(item.value)
    } else if (item.kind === "file") {
      root.media.insertFileMention(item.value, item.entryType)
    } else if (item.kind === "skill") {
      root.activateSkill(item.value)
    } else if (item.kind === "opencode-command") {
      root.workspace.runOpenCodeCommand(item.value, "")
    } else if (item.kind === "device") {
      root.useDevice(item.value)
    } else if (item.kind === "command" && item.run) {
      item.run(root, item.args || "")
    }
  }

  function paletteItems(query) {
    return Commands.search(root, query, root.paletteMode)
  }

  function runDetached(args) {
    Quickshell.execDetached(args)
  }

  function runInTerminal(command) {
    Quickshell.execDetached(["omarchy-launch-floating-terminal-with-presentation", command])
  }

  function openYylvaTerminal() {
    // The development installer changes moduleName to yylva-dev. Keep the
    // matching wrapper, daemon and session state together in both profiles.
    logic.runDetached([root.moduleName === "yylva-dev" ? "yylva-dev" : "yylva", "terminal"])
  }

  function notify(text) {
    if (!root.notificationsEnabled) return
    Quickshell.execDetached(["omarchy-notification-send", "yylva_", String(text).substring(0, 180)])
  }

  function toggleNotifications() {
    root.notificationsEnabled = !root.notificationsEnabled
    root.saveState()
    root.statusText = "Notifications: " + (root.notificationsEnabled ? "on" : "off")
  }
}
