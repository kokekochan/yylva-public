import QtQuick
import Quickshell.Io
import qs.Commons

// Commands for the selected service, integrations and version control.
QtObject {
  id: logic
  required property var root

  function showMcp() {
    root.api.fetchMcp(root.workspaceDirectory, function(ok, servers, error) {
      if (!ok) {
        root.errorText = error
        return
      }
      var lines = []
      for (var i = 0; i < servers.length; i++) {
        var server = servers[i]
        var status = server.status ? server.status.status : "unknown"
        var extra = server.status && server.status.error ? " — " + server.status.error : ""
        lines.push(server.name + " · " + status + extra)
      }
      root.appendInfo("MCP", lines.length ? lines.join("\n") : "No MCP servers")
    })
  }

  function mcpConnect(name) {
    if (!name) return
    root.api.mcpConnect(name, root.workspaceDirectory, function(ok, error) {
      if (!ok) root.errorText = error
      else root.statusText = "MCP connected: " + name
    })
  }

  function mcpDisconnect(name) {
    if (!name) return
    root.api.mcpDisconnect(name, root.workspaceDirectory, function(ok, error) {
      if (!ok) root.errorText = error
      else root.statusText = "MCP disconnected: " + name
    })
  }

  function showIntegrations() {
    root.api.fetchIntegrations(root.workspaceDirectory, function(ok, integrations, error) {
      if (!ok) {
        root.errorText = error
        return
      }
      var lines = []
      for (var i = 0; i < integrations.length; i++) {
        var integration = integrations[i]
        var connections = integration.connections || []
        var names = []
        for (var j = 0; j < connections.length; j++)
          names.push(connections[j].label || connections[j].name || connections[j].id || connections[j].type)
        lines.push(integration.name + " (" + integration.id + ")" + (names.length ? " · " + names.join(", ") : ""))
      }
      root.appendInfo("Integrations", lines.length ? lines.join("\n") : "No integrations")
    })
  }

  function showCredentials() {
    root.api.fetchCredentials(function(ok, credentials, error) {
      if (!ok) {
        root.errorText = error
        return
      }
      var lines = []
      for (var i = 0; i < credentials.length; i++) {
        var credential = credentials[i]
        lines.push(credential.id + " · " + credential.integrationID + " · " + credential.label + (credential.active ? " · active" : ""))
      }
      root.appendInfo("Credentials", lines.length ? lines.join("\n") : "No credentials")
    })
  }

  function logoutCredential(id) {
    if (!id) {
      root.errorText = "Usage: /auth-logout <credential id>"
      return
    }
    root.api.deleteCredential(id, function(ok, error) {
      if (!ok) root.errorText = error
      else root.statusText = "Credential removed"
    })
  }

  function switchCredential(id) {
    if (!id) {
      root.errorText = "Usage: /auth-switch <credential id>"
      return
    }
    root.api.activateCredential(id, function(ok, error) {
      if (!ok) root.errorText = error
      else root.statusText = "Credential activated"
    })
  }

  function showPlugins() {
    root.api.fetchPlugins(root.workspaceDirectory, function(ok, plugins, error) {
      if (!ok) {
        root.errorText = error
        return
      }
      var lines = []
      for (var i = 0; i < plugins.length; i++) {
        var plugin = plugins[i]
        var state = plugin.state ? plugin.state.status : "unknown"
        var source = plugin.source ? plugin.source.type : ""
        lines.push((plugin.id || source) + " · " + state + (source ? " · " + source : ""))
      }
      root.appendInfo("Plugins", lines.length ? lines.join("\n") : "No plugins")
    })
  }

  function updatePlugins(targets) {
    var list = String(targets || "").trim() === "" ? [] : String(targets).trim().split(/\s+/)
    if (list.length === 0) {
      root.errorText = "Usage: /plugin-update <target...>"
      return
    }
    root.api.updatePlugins(list, root.workspaceDirectory, function(ok, error) {
      if (!ok) root.errorText = error
      else root.statusText = "Plugins updated"
    })
  }

  function showConfig() {
    root.api.fetchConfig(root.workspaceDirectory, function(ok, entries, error) {
      if (!ok) {
        root.errorText = error
        return
      }
      var lines = []
      for (var i = 0; i < entries.length; i++) {
        var entry = entries[i]
        lines.push(entry.type + (entry.path ? " · " + entry.path : ""))
      }
      root.appendInfo("Config", lines.length ? lines.join("\n") : "No config entries")
    })
  }

  function showService() {
    root.api.fetchServerInfo(function(ok, info, error) {
      if (!ok) {
        root.errorText = error
        return
      }
      var lines = [
        "Version: " + (info.version || "?"),
        "PID: " + (info.pid || "?"),
        "URLs: " + (info.urls || []).join(", ")
      ]
      root.appendInfo("Service", lines.join("\n"))
    })
  }

  function reloadService() {
    root.api.reloadLocation(function(ok, error) {
      if (!ok) {
        root.errorText = error
        return
      }
      root.statusText = "OpenCode configuration reloaded"
      root.refreshModels()
      root.refreshCatalogs()
      root.refreshSessions()
    })
  }

  function showStats() {
    root.api.fetchSessionStats(function(ok, stats, error) {
      if (!ok) {
        root.errorText = error
        return
      }
      var tokens = stats.tokens || {}
      var tools = stats.tools && stats.tools.totals ? stats.tools.totals : null
      var lines = [
        "Sessions: " + (stats.sessions || 0),
        "Prompts: " + (stats.prompts || 0),
        "Steps: " + (stats.steps || 0),
        "Tokens: " + root.formatTokens(Number(tokens.input || 0) + Number(tokens.output || 0) + Number(tokens.reasoning || 0)),
        "Cost: $" + Number(stats.cost || 0).toFixed(2),
        "Active days: " + (stats.activeDays || 0)
      ]
      if (tools) lines.push("Tools: " + (tools.calls || 0) + " calls, " + (tools.failed || 0) + " failed")
      root.appendInfo("Stats", lines.join("\n"))
    })
  }

  function exportSessionJson() {
    if (root.sessionId === "") {
      root.errorText = "No chat to export"
      return
    }
    var id = root.sessionId
    root.api.exportSession(id, function(ok, data, error) {
      if (!ok) {
        root.errorText = error
        return
      }
      var path = root.stateDir + "/session-" + id + "-" + Date.now() + ".json"
      logic.jsonExportFile.path = path
      logic.jsonExportFile.setText(JSON.stringify(data, null, 2))
      root.statusText = "Exported session to " + path
    })
  }

  function importSessionFile(path) {
    var value = String(path || "").trim()
    if (value === "") {
      root.errorText = "Usage: /import-json <path>"
      return
    }
    logic.importFile.ownerGeneration = root.serviceGeneration
    logic.importFile.path = value
    logic.importFile.reload()
  }

  function handleImportFile() {
    var data = null
    try {
      data = JSON.parse(logic.importFile.text())
    } catch (e) {
      data = null
    }
    if (!data || !data.info || !data.messages) {
      root.errorText = "Invalid session export"
      return
    }
    root.api.importSession({ info: data.info, messages: data.messages }, function(ok, imported, error) {
      if (!ok) {
        root.errorText = error
        return
      }
      if (imported && imported.id) root.openSession(imported.id)
      root.refreshSessions()
    })
  }

  function showVcs() {
    root.api.fetchVcs(root.workspaceDirectory, function(ok, vcs, error) {
      if (!ok) {
        root.errorText = error
        return
      }
      root.api.fetchVcsStatus(root.workspaceDirectory, function(statusOk, files) {
        var lines = []
        if (vcs) {
          var branch = vcs.branch || {}
          lines.push("Branch: " + (branch.current || "?") + (branch.default ? " (default " + branch.default + ")" : ""))
        }
        if (statusOk) {
          for (var i = 0; i < files.length; i++)
            lines.push(files[i].status + " " + files[i].file + " +" + (files[i].additions || 0) + "/-" + (files[i].deletions || 0))
        }
        root.appendInfo("VCS", lines.length ? lines.join("\n") : "No VCS information")
      })
    })
  }

  function showWorktrees() {
    root.api.fetchLocation(root.workspaceDirectory, function(ok, location, error) {
      if (!ok) {
        root.errorText = error
        return
      }
      var projectId = location && location.project ? location.project.id : ""
      root.api.fetchWorktrees(projectId, function(worktreesOk, worktrees) {
        if (!worktreesOk) {
          root.errorText = "Could not list worktrees"
          return
        }
        var lines = []
        for (var i = 0; i < worktrees.length; i++) lines.push(worktrees[i].directory)
        root.appendInfo("Worktrees", lines.length ? lines.join("\n") : "No worktrees")
      })
    })
  }

  function createWorktree(name) {
    root.api.fetchLocation(root.workspaceDirectory, function(ok, location, error) {
      if (!ok) {
        root.errorText = error
        return
      }
      var projectId = location && location.project ? location.project.id : ""
      root.api.createWorktree(projectId, name, function(created, info, createError) {
        if (!created) {
          root.errorText = createError
          return
        }
        root.appendInfo("Worktrees", "Created " + (info && info.directory ? info.directory : "worktree"))
      })
    })
  }

  function refreshWorktrees() {
    root.api.fetchLocation(root.workspaceDirectory, function(ok, location, error) {
      if (!ok) {
        root.errorText = error
        return
      }
      var projectId = location && location.project ? location.project.id : ""
      root.api.refreshWorktrees(projectId, function(refreshed, refreshError) {
        if (!refreshed) root.errorText = refreshError
        else root.statusText = "Worktrees refreshed"
      })
    })
  }

  function deleteWorktree(directory) {
    if (!directory) {
      root.errorText = "Usage: /worktree-delete <path>"
      return
    }
    root.api.fetchLocation(root.workspaceDirectory, function(ok, location, error) {
      if (!ok) {
        root.errorText = error
        return
      }
      var projectId = location && location.project ? location.project.id : ""
      root.api.deleteWorktree(projectId, directory, function(deleted, deleteError) {
        if (!deleted) root.errorText = deleteError
        else root.statusText = "Worktree removed"
      })
    })
  }

  function mcpAdd(name, command) {
    if (!name || !command) {
      root.errorText = "Usage: /mcp-add <name> <command...>"
      return
    }
    root.api.addMcp(name, command.split(/\s+/), root.workspaceDirectory, function(ok, error) {
      if (!ok) root.errorText = error
      else root.statusText = "MCP added: " + name
    })
  }

  function mcpRemove(name) {
    if (!name) return
    root.api.removeMcp(name, root.workspaceDirectory, function(ok, error) {
      if (!ok) root.errorText = error
      else root.statusText = "MCP removed: " + name
    })
  }

  function authLogin() {
    root.runInTerminal("opencode auth login")
  }

  function mcpAuth(name) {
    if (!name) {
      root.errorText = "Usage: /mcp-auth <name>"
      return
    }
    root.runInTerminal("opencode mcp auth " + Util.shellQuote(name))
  }

  function serviceRestart() {
    root.client.restartBackend(function(ok, status, data, error) {
      if (!ok) root.errorText = error || "could not restart backend"
      else root.statusText = "Backend service restarting"
    })
  }

  function servicePair() {
    root.runInTerminal("opencode pair")
  }

  function showDiff() {
    if (root.sessionId === "") {
      root.errorText = "No chat to diff"
      return
    }
    root.api.fetchSessionDiff(root.sessionId, function(ok, files, error) {
      if (!ok) {
        root.errorText = error
        return
      }
      if (files.length === 0) {
        root.appendInfo("Diff", "No file changes")
        return
      }
      var lines = []
      for (var i = 0; i < files.length; i++) {
        var file = files[i]
        lines.push(file.status + " " + file.file + " +" + (file.additions || 0) + "/-" + (file.deletions || 0))
        if (file.patch) lines.push(String(file.patch).substring(0, 3000))
      }
      root.appendInfo("Diff", lines.join("\n\n"))
    })
  }

  function revertLast() {
    if (root.sessionId === "" || root.lastUserMessageId === "") {
      root.errorText = "No user turn to revert"
      return
    }
    var id = root.sessionId
    var serial = root.requestSerial
    root.api.stageRevert(id, root.lastUserMessageId, function(ok, error) {
      if (serial !== root.requestSerial || id !== root.sessionId) return
      if (!ok) {
        root.errorText = error
        return
      }
      root.api.commitRevert(id, function(committed, commitError) {
        if (serial !== root.requestSerial || id !== root.sessionId) return
        if (!committed) root.errorText = commitError
        else root.statusText = "Reverted last turn"
      })
    })
  }

  function clearRevert() {
    if (root.sessionId === "") return
    root.api.clearRevert(root.sessionId, function(ok, error) {
      if (!ok) root.errorText = error
      else root.statusText = "Revert cleared"
    })
  }

  function runShellCommand(command) {
    var value = String(command || "").trim()
    if (value === "") {
      root.errorText = "Usage: /sh <command>"
      return
    }
    root.statusText = "Running shell…"
    logic.shellMonitor.start(root.workspaceDirectory, value)
  }

  function stopShell() {
    logic.shellMonitor.stop()
  }

  readonly property FileView jsonExportFile: FileView {
    atomicWrites: true
    printErrors: false
  }

  readonly property FileView importFile: FileView {
    property int ownerGeneration: -1
    printErrors: false
    onLoaded: if (ownerGeneration === root.serviceGeneration) logic.handleImportFile()
  }

  readonly property ShellMonitor shellMonitor: ShellMonitor {
    api: root.api
    device: root.currentDeviceId
    generation: root.serviceGeneration
    onOutputReady: function(command, output) {
      root.appendInfo("Shell", "$ " + command + "\n" + (output || "(no output)"))
      root.statusText = ""
    }
    onStopped: root.statusText = "Shell stopped"
    onFailed: function(message) {
      if (!logic.shellMonitor.active) root.statusText = ""
      root.errorText = message
    }
  }
}
