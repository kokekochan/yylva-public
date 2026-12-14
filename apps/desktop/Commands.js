.pragma library
.import "ModelNames.js" as Names

// Command registry for the panel, slash commands and command palette.
// Every entry is plain data plus a function that receives the panel root.

function command(id, title, category, icon, shortcut, keywords, hint, run) {
  return {
    kind: "command",
    id: id,
    title: title,
    category: category,
    icon: icon,
    shortcut: shortcut || ">" + id,
    keywords: keywords || "",
    hint: hint || "",
    run: run
  }
}

function all(root) {
  return [
    command("manager.inbox", "Inbox", "Workspace", "", "Ctrl+1", "needs me attention", "", root => root.panelContent.showInbox()),
    command("manager.chat", "Chat", "Workspace", "", "Ctrl+2", "conversation prompt", "", root => root.showChat()),
    command("manager.runs", "All runs", "Workspace", "", "Alt+1", "running completed", "", root => root.panelContent.showRuns()),
    command("manager.device", "Choose device", "Workspace", "", "Ctrl+D", "local remote", "", root => root.openPalette("devices", "")),
    command("manager.effort", "Choose model effort", "Models", "", "Ctrl+E", "reasoning", "", root => root.panelContent.pickEffort()),
    command("manager.image", "Choose image", "Agent", "", "Ctrl+I", "attach image", "", root => {
      root.showChat()
      root.attachmentDialog.open()
    }),
    command("manager.send", "Send prompt", "Agent", "", "Ctrl+Enter", "chat draft", "", root => root.sendFromInput()),
    command("chat.new", "New chat", "Agent", "󰐕", "Ctrl+N", "reset fresh clear", "", function(root) { root.resetChat() }),
    command("chat.setup", "Chat setup", "Agent", "", "/setup", "configure provider api key gateway hermes openclaw dot anthropic agents.md", "", root => root.openChatSetup()),
    command("chat.stop", "Stop current run", "Agent", "󰓛", "Esc", "interrupt cancel abort", "", function(root) { root.stopCurrent() }),
    command("chat.retry", "Retry last prompt", "Agent", "󰑐", "", "again repeat", "", function(root) { root.retryLast() }),
    command("chat.compact", "Compact session", "Agent", "󰀼", "", "context tokens summarize", "", function(root) { root.compactSession() }),
    command("chat.clear", "Clear view", "Agent", "󰅖", "Ctrl+L", "screen", "", function(root) { root.clearView() }),
    command("queue.clear", "Clear queued prompts", "Agent", "󰆴", "", "pending", "", function(root) { root.clearQueue() }),

    command("chats.next", "Next chat", "Chats", "󰭹", "Ctrl+Tab", "session", "", function(root) { root.nextChat(1) }),
    command("chats.previous", "Previous chat", "Chats", "󰭹", "Ctrl+Shift+Tab", "session", "", function(root) { root.nextChat(-1) }),
    command("chats.pin", "Pin / unpin chat", "Chats", "󰐃", "", "favorite", "", function(root) { root.pinCurrentSession() }),
    command("chats.rename", "Rename chat", "Chats", "󰏫", "", "title", "new title", function(root, args) { root.renameCurrentSession(args) }),
    command("chats.fork", "Fork chat", "Chats", "󰆊", "", "branch copy", "", function(root) { root.forkCurrentSession() }),
    command("chats.delete", "Delete chat", "Chats", "󰆴", "", "remove", "", function(root) { root.deleteCurrentSession() }),
    command("chats.search", "Search chats", "Chats", "󰍉", "Ctrl+H", "find session", "", function(root) { root.openPalette("chats", "") }),
    command("chats.find", "Search all chat text", "Chats", "󰍉", "", "full text grep", "query", function(root, args) { root.findAllChats(args) }),
    command("chats.replay", "Replay chat prompts", "Chats", "󰑐", "", "rerun repeat", "", function(root) { root.replayCurrent() }),
    command("chats.all", "Show all / recent chats", "Chats", "󰋚", "", "history prune", "", function(root) { root.toggleAllChats() }),

    command("models.pick", "Switch model", "Models", "󰚩", "Ctrl+K", "provider", "model name", function(root, args) { root.openPalette("models", args || "") }),
    command("models.next", "Next model", "Models", "󰚩", "", "cycle", "", function(root) { root.cycleModel(1) }),
    command("models.previous", "Previous model", "Models", "󰚩", "", "cycle", "", function(root) { root.cycleModel(-1) }),
    command("models.ergo", "Use Ergo", "Models", "󰚩", "", "amazon bedrock", "", function(root) { root.selectModelByName("ergo") }),
    command("models.sonnet", "Use Claude Sonnet", "Models", "󰚩", "", "anthropic", "", function(root) { root.selectModelByName("sonnet") }),
    command("models.kimi", "Use Kimi", "Models", "󰚩", "", "moonshot", "", function(root) { root.selectModelByName("kimi") }),

    command("view.agents", "Show Agents usage", "View", "󰓎", "Ctrl+4", "limits accounts providers", "", function(root) { root.toggleAgents() }),
    command("view.sidebar", "Toggle sidebar", "View", "󰍜", "Ctrl+B", "chats models hide", "", function(root) { root.toggleSidebar() }),
    command("view.history", "Search prompt history", "View", "󰋚", "Ctrl+R", "commands previous", "", function(root) { root.openPalette("history", "") }),
    command("view.palette", "Command palette", "View", "󰌌", "Ctrl+Shift+P", "palette commands", "", function(root) { root.openPalette("all", "") }),
    command("quick.open", "Quick chat from selection", "View", "󰭹", "", "primary clipboard selection", "", function(root) { root.readClipboard("quick") }),
    command("view.copy", "Copy last answer", "Export", "󰈙", "", "clipboard", "", function(root) { root.copyLastAnswer() }),
    command("view.export", "Export chat as Markdown", "Export", "󰈇", "", "save file", "", function(root) { root.exportChat() }),
    command("view.notify", "Toggle completion notifications", "View", "󰂚", "", "desktop alerts", "", function(root) { root.toggleNotifications() }),
    command("changelog.open", "What changed", "View", "󰈙", "Ctrl+Shift+L", "changelog updates history", "", function(root) { root.showChangelogPanel() }),
    command("changelog.add", "Add changelog entry", "View", "󰈙", "", "changelog update note", "title | change 1; change 2", function(root, args) {
      var parts = String(args || "").split("|")
      var title = parts.shift().trim()
      var changes = parts.join("|").split(";").map(function(s) { return s.trim() }).filter(function(s) { return s !== "" })
      if (title === "" || changes.length === 0) {
        root.statusText = "Usage: /changelog-add Title | change 1; change 2"
        return
      }
      root.addChangelogEntry(title, changes, [])
      root.statusText = "Changelog updated"
    }),

    command("preset.system", "Preset: System", "Presets", "󰒘", "", "sysadmin omarchy", "", function(root) { root.setPreset("system") }),
    command("preset.code", "Preset: Code", "Presets", "󰆍", "", "project programming", "", function(root) { root.setPreset("code") }),
    command("preset.diagnose", "Preset: Diagnose", "Presets", "󰍉", "", "debug logs", "", function(root) { root.setPreset("diagnose") }),
    command("preset.research", "Preset: Research", "Presets", "󰖟", "", "web docs", "", function(root) { root.setPreset("research") }),
    command("preset.workspace", "Set workspace directory", "Presets", "󰉋", "", "cwd project path", "absolute path", function(root, args) { root.setWorkspace(args) }),
    command("git.changes", "Git changed files and diff", "Git", "󰊢", "Ctrl+3", "git diff changed files stage commit branch", "", function(root) { root.gitOpen = !root.gitOpen }),
    command("github.open", "Open GitHub repo (clone, then work in it)", "GitHub", "󰊤", "", "git clone codex repository checkout", "owner/name", function(root, args) { root.openGithubRepo(args) }),
    command("github.refresh", "Refresh GitHub repos", "GitHub", "󰊤", "", "git list repositories", "", function(root) { root.loadGithubRepos(true) }),
    command("github.publish", "Commit all changes, push and open PR", "GitHub", "󰊤", "", "git publish commit push pull request pr codex ship", "commit message", function(root, args) { root.publishGithub(args, false) }),
    command("github.draft", "Commit all changes, push and open draft PR", "GitHub", "󰊤", "", "git publish commit push pull request pr draft", "commit message", function(root, args) { root.publishGithub(args, true) }),
    command("preset.safety", "Review pending permissions", "Presets", "󰒘", "", "approval safe", "", function(root) { root.reviewPermissions() }),
    command("permission.allow", "Allow this request once", "Presets", "󰄬", "", "approve once", "", function(root) { root.replyPermission("once") }),
    command("permission.deny", "Deny pending permission", "Presets", "󰅖", "", "reject", "", function(root) { root.replyPermission("reject") }),
    command("form.answer", "Answer pending question", "Agent", "󰍉", "", "question form choice input", "", function(root) {
      if (root.pendingForms.length === 0) {
        root.statusText = "No pending question"
        return
      }
      root.surfaceActions()
    }),
    command("form.cancel", "Cancel pending question", "Agent", "󰅖", "", "question form dismiss", "", function(root) {
      if (root.pendingForms.length === 0) {
        root.statusText = "No pending question"
        return
      }
      root.cancelForm(root.pendingForms[0], "Cancelled from command")
    }),

    command("job.background", "Run prompt in background", "Jobs", "󰐊", "", "detached session", "prompt", function(root, args) { root.startBackground(args, "Background") }),
    command("job.watch", "Watch with a prompt", "Jobs", "󰈈", "", "monitor", "what to watch", function(root, args) { root.startBackground(args, "Watch") }),
    command("job.list", "List background jobs", "Jobs", "󰋚", "", "tasks", "", function(root) { root.showJobs() }),
    command("job.compare", "Compare two models", "Jobs", "󰆊", "", "side by side", "prompt", function(root, args) { root.compareModels(args) }),

    command("attachment.add", "Attach a file", "Agent", "󰉋", "", "context path image", "absolute path", function(root, args) { root.attachImage(args) }),
    command("attachment.clear", "Clear attachments", "Agent", "󰆴", "", "files", "", function(root) { root.clearAttachments() }),
    command("clipboard.insert", "Insert clipboard", "Agent", "󰈙", "", "paste selection", "", function(root) { root.readClipboard("input") }),
    command("clipboard.attach", "Attach clipboard", "Agent", "󰈙", "", "paste selection", "", function(root) { root.readClipboard("attach") }),
    command("clipboard.image", "Attach clipboard image", "Agent", "󰈙", "Ctrl+Shift+V", "paste image", "", function(root) { root.readClipboardImage() }),
    command("dictation.toggle", "Toggle voice dictation", "Agent", "󰍉", "", "microphone speech voice", "", function(root) { root.toggleDictation() }),
    command("dictation.install", "Install FOSS dictation", "Agent", "󰍉", "", "voxtype whisper speech", "", function(root) { root.installDictationFoss() }),
    command("snippet.insert", "Insert snippet", "Agent", "󰈙", "", "template", "snippet name", function(root, args) { root.insertSnippet(args) }),

    command("system.snapshot", "Create Omarchy snapshot", "System", "󰀼", "", "backup restore", "", function(root) { root.runDetached(["omarchy", "snapshot"]) }),
    command("system.update", "Run Omarchy update", "System", "󰚰", "", "upgrade packages", "", function(root) { root.runInTerminal("omarchy update") }),
    command("mao.ask", "What would Mao do?", "Quotations", "", "", "mao quotation advice book", "describe the problem",
      function(root, args) { root.askMao(args) }),
    command("system.diagnose", "Diagnose this machine", "System", "󰍉", "", "debug health", "", function(root) { root.sendText("Run omarchy-debug --no-sudo --print and summarize any problems.") }),
    command("system.lock", "Lock screen", "System", "󰒘", "", "away", "", function(root) { root.runDetached(["omarchy", "system", "lock"]) }),

    command("agent.set", "Set session agent", "Models", "󰚩", "", "agent persona", "agent id", function(root, args) { root.setAgent(args) }),
    command("skill.activate", "Activate a skill", "Models", "󰓎", "", "skill", "skill id", function(root, args) { root.activateSkill(args) }),
    command("terminal.yylva", "Open Yylva in a terminal", "View", "", "Ctrl+Alt+T", "chat tui algiz terminal", "", function(root) { root.openYylvaTerminal() }),
    command("terminal.new", "New terminal (tiled)", "System", "", "Ctrl+Shift+T", "terminal window open tile grid foot", "", function(root) { root.newTiledTerminal(false) }),
    command("terminal.tile", "Tile terminals", "System", "󰕰", "", "terminal arrange grid layout", "", function(root) { root.newTiledTerminal(true) }),
    command("shell.run", "Run shell command", "System", "󰆍", "", "terminal bash", "command", function(root, args) { root.runShellCommand(args) }),
    command("shell.stop", "Stop shell command", "System", "󰓛", "", "kill", "", function(root) { root.stopShell() }),
    command("stats.show", "Show usage stats", "View", "󰓎", "", "cost tokens", "", function(root) { root.showStats() }),
    command("mcp.list", "List MCP servers", "System", "󰒓", "", "tools", "", function(root) { root.showMcp() }),
    command("mcp.connect", "Connect MCP server", "System", "󰒓", "", "tools", "server name", function(root, args) { root.mcpConnect(args) }),
    command("mcp.disconnect", "Disconnect MCP server", "System", "󰒓", "", "tools", "server name", function(root, args) { root.mcpDisconnect(args) }),
    command("mcp.add", "Add MCP server", "System", "󰒓", "", "tools", "name command", function(root, args) {
      var parts = String(args || "").split(/\s+/)
      root.mcpAdd(parts.shift(), parts.join(" "))
    }),
    command("mcp.remove", "Remove MCP server", "System", "󰒓", "", "tools", "server name", function(root, args) { root.mcpRemove(args) }),
    command("mcp.auth", "Authenticate MCP server", "System", "󰒓", "", "oauth", "server name", function(root, args) { root.mcpAuth(args) }),
    command("integration.list", "List integrations", "System", "󰒓", "", "auth providers", "", function(root) { root.showIntegrations() }),
    command("auth.login", "Log in to an integration", "System", "󰒓", "", "oauth credentials", "", function(root) { root.authLogin() }),
    command("auth.list", "List credentials", "System", "󰒓", "", "accounts", "", function(root) { root.showCredentials() }),
    command("auth.logout", "Remove a credential", "System", "󰒓", "", "account", "credential id", function(root, args) { root.logoutCredential(args) }),
    command("auth.switch", "Switch active credential", "System", "󰒓", "", "account", "credential id", function(root, args) { root.switchCredential(args) }),
    command("plugin.list", "List plugins", "System", "󰒓", "", "extensions", "", function(root) { root.showPlugins() }),
    command("plugin.update", "Update plugins", "System", "󰚰", "", "extensions", "target", function(root, args) { root.updatePlugins(args) }),
    command("config.show", "Show config sources", "System", "󰒓", "", "settings", "", function(root) { root.showConfig() }),
    command("service.show", "Show OpenCode service", "System", "󰒓", "", "server status", "", function(root) { root.showService() }),
    command("service.reload", "Reload OpenCode config", "System", "󰑐", "", "restart", "", function(root) { root.reloadService() }),
    command("service.restart", "Restart OpenCode service", "System", "󰑐", "", "server", "", function(root) { root.serviceRestart() }),
    command("service.pair", "Pair a browser or app", "System", "󰒓", "", "remote connect", "", function(root) { root.servicePair() }),
    command("device.list", "List devices", "System", "󰒓", "", "remote machines sync", "", function(root) { root.showDevices() }),
    command("device.use", "Use a device", "System", "󰒓", "", "remote machine switch", "device id", function(root, args) { root.useDevice(args) }),
    command("device.add", "Add a device", "System", "󰒓", "", "remote machine pair", "id [kind] url credential [name]", function(root, args) { root.addDevice(args) }),
    command("device.remove", "Remove a device", "System", "󰒓", "", "remote machine unpair", "device id", function(root, args) { root.removeDevice(args) }),
    command("remote-harness.config", "Pair RemoteHarness", "System", "󰒓", "", "harness adapter", "base-url token", function(root, args) { root.configureRemoteHarness(args) }),
    command("sync.now", "Sync devices", "System", "󰑐", "", "remote parity", "", function(root) { root.syncNow() }),
    command("vcs.status", "Show VCS status", "System", "󰊢", "", "git branch", "", function(root) { root.showVcs() }),
    command("worktree.list", "List worktrees", "System", "󰉋", "", "git", "", function(root) { root.showWorktrees() }),
    command("worktree.create", "Create worktree", "System", "󰉋", "", "git", "name", function(root, args) { root.createWorktree(args) }),
    command("worktree.refresh", "Refresh worktrees", "System", "󰉋", "", "git", "", function(root) { root.refreshWorktrees() }),
    command("worktree.delete", "Delete worktree", "System", "󰉋", "", "git", "path", function(root, args) { root.deleteWorktree(args) }),
    command("session.diff", "Show session diff", "Chats", "󰈙", "", "changes patch", "", function(root) { root.showDiff() }),
    command("session.revert", "Revert last turn", "Chats", "󰑐", "", "undo", "", function(root) { root.revertLast() }),
    command("session.revert.clear", "Clear staged revert", "Chats", "󰅖", "", "undo", "", function(root) { root.clearRevert() }),
    command("session.export.json", "Export session JSON", "Export", "󰈇", "", "save", "", function(root) { root.exportSessionJson() }),
    command("session.import.json", "Import session JSON", "Export", "󰈇", "", "load", "path", function(root, args) { root.importSessionFile(args) }),
    command("session.archive", "Archive chat", "Chats", "󰀼", "", "hide", "", function(root) { root.archiveCurrentSession(true) }),
    command("session.unarchive", "Restore archived chat", "Chats", "󰀼", "", "unhide", "", function(root) { root.archiveCurrentSession(false) }),

    command("orchestrator.open", "Open orchestrator", "Agent", "󰓎", "Ctrl+Shift+O", "multi agent planner executor", "", function(root) { root.openOrchestrator("", "") }),
    command("orchestrator.plan", "Plan only (no edits)", "Agent", "󰓎", "", "plan read-only planner", "goal", function(root, args) { root.openOrchestrator("plan", args) }),
    command("orchestrator.pair", "Orchestrate: plan, execute, review", "Agent", "󰓎", "", "planner executor", "goal", function(root, args) { root.openOrchestrator("pair", args) }),
    command("orchestrator.team", "Team: parallel workers", "Agent", "󰓎", "", "swarm workers", "goal", function(root, args) { root.openOrchestrator("team", args) }),
    command("orchestrator.boost", "Boost: challenge and verify", "Agent", "󰓎", "", "deep reasoning", "goal", function(root, args) { root.openOrchestrator("boost", args) }),
    command("help", "Show all commands", "View", "󰌌", "", "help", "", function(root) { root.openPalette("all", "") })
  ].filter(function(item) {
    if (item.id === "mao.ask") return root?.quotesEnabled === true
    if (item.id === "terminal.tile" || item.id === "terminal.new") return root?.tilingEnabled === true
    if (item.id === "manager.send") return root?.managerView === "chat" && !root.busy &&
       root.serviceReady && (!!root.panelContent?.input?.text?.trim() || !!root.imageAttachments?.length)
    if (item.id === "manager.effort") return !!root?.currentModel?.effortVariants?.length
    return true
  }).concat(contextCommands(root)).concat(themeCommands(root)).concat(githubRepoCommands(root))
}

function contextCommands(root) {
  const commands = root?.panelContent?.contextActions || []
  const runIds = { approvePlan: "approve", cancel: "cancel", pause: "pause", resume: "resume", export: "export" }
  return commands.filter(action => action?.enabled).map(action => {
    const alias = root.managerView === "run" && !root.gitOpen && runIds[action.objectName]
    return command(alias ? "orchestrator." + alias : "manager." + action.objectName, action.text, "Current view", "", action.shortcut,
      "current view", "", function(owner) {
        // A refresh may have changed the selection while the palette was open.
        if (owner?.panelContent?.contextActions?.indexOf(action) >= 0 && action.enabled) action.trigger()
      })
  })
}

function githubRepoCommands(root) {
  var repos = root && root.githubRepos instanceof Array ? root.githubRepos : []
  return repos.map(function(repo) {
    var name = String(repo.repo || "")
    return command("github.repo." + name, "Open repo: " + name, "GitHub", repo["private"] ? "󰌾" : "󰊤", "", "git clone codex " + (repo.description || ""), "", function(root) { root.openGithubRepo(name) })
  })
}

// yylva_ colours, taken from the current Omarchy theme's palette.
var THEME_NAMES = {
  accent: "theme accent", color1: "red", color2: "green", color3: "yellow", color4: "blue",
  color5: "magenta", color6: "cyan", color8: "slate", color9: "bright red", color10: "bright green",
  color11: "bright yellow", color12: "bright blue", color13: "bright magenta", color14: "bright cyan", foreground: "text"
}

function swatch(id, title, color, keywords, hint, run) {
  var item = command(id, title, "Theme", "󰏘", "", "colour color theme accent rgba " + keywords, hint, run)
  if (color) item.swatchColor = color
  return item
}

function themeCommands(root) {
  var palette = root && root.themePalette ? root.themePalette : {}
  var list = [
    swatch("theme.yylva-green", "Theme: Yylva Green (default)", "#5eea8c", "yylva green default tokens", "", function(root) { root.setThemeMode("yylva-green") }),
    swatch("theme.system", "Theme: System", palette.accent || palette.color2 || "", "system theme tokens follow Omarchy", "", function(root) { root.setThemeMode("system") }),
    swatch("theme.germania", "yylva_ theme: Germania (saturated green)", palette.color2 ? tone(palette.color2, 1.5, 2.8) : "", "germania green default yylva_ preset", "",
      function(root) { root.applyPreset("color2", 1.5, 2.8, "Germania") }),
    swatch("theme.mint", "yylva_ theme: dark mint", palette.color2 ? tone(palette.color2, 1.3, 1) : "", "mint muted green preset", "",
      function(root) { root.applyPreset("color2", 1.3, 1, "dark mint") }),
    swatch("theme.saturate", "Accent: more saturated", "", "saturation vivid", "", function(root) { root.setAccentSaturation(root.accentSaturation * 1.2) }),
    swatch("theme.desaturate", "Accent: less saturated", "", "saturation muted", "", function(root) { root.setAccentSaturation(root.accentSaturation / 1.2) }),
    swatch("theme.custom", "Accent: custom colour…", "", "custom hex rgba rgb", "color2, #2e8f76 or rgba(46,143,118,0.9)",
      function(root, args) { root.setAccent(args) }),
    swatch("theme.darker", "Accent: darker", "", "shade dark", "", function(root) { root.setAccentShade(root.accentShade * 1.15) }),
    swatch("theme.lighter", "Accent: lighter", "", "shade light bright", "", function(root) { root.setAccentShade(root.accentShade / 1.15) }),
    swatch("theme.pure", "Accent: exact theme shade", "", "shade normal plain", "", function(root) { root.setAccentShade(1) }),
    swatch("theme.alpha", "Accent opacity…", "", "alpha transparency", "10-100%", function(root, args) { root.setAccentAlpha(args) }),
    swatch("theme.opacity", "Background opacity…", "", "alpha transparency window glass", "40-100%", function(root, args) { root.setPanelOpacity(args) }),
    swatch("theme.opacity.100", "Background: solid", "", "opacity alpha", "", function(root) { root.setPanelOpacity(1) }),
    swatch("theme.opacity.90", "Background: 90%", "", "opacity alpha", "", function(root) { root.setPanelOpacity(0.9) }),
    swatch("theme.opacity.75", "Background: 75%", "", "opacity alpha glass", "", function(root) { root.setPanelOpacity(0.75) }),
    swatch("theme.reset", "Reset Yylva Green", "", "default reset", "", function(root) { root.resetAccent() })
  ]
  var keys = Object.keys(THEME_NAMES)
  for (var i = 0; i < keys.length; i++) {
    var key = keys[i]
    if (!palette[key]) continue
    list.push(swatch("theme.key." + key, "Accent: " + THEME_NAMES[key] + " (" + key + ")", palette[key], key + " " + THEME_NAMES[key], "",
      (function(k) { return function(root) { root.setAccent(k) } })(key)))
  }
  return list
}

// Same maths as Panel.computeBrand, for the menu's colour chips.
function tone(hex, shade, saturation) {
  var h = String(hex).replace("#", "")
  var r = parseInt(h.substr(0, 2), 16) / 255, g = parseInt(h.substr(2, 2), 16) / 255, b = parseInt(h.substr(4, 2), 16) / 255
  var max = Math.max(r, g, b), min = Math.min(r, g, b), l = (max + min) / 2, d = max - min, hue = 0, s = 0
  if (d > 0) {
    s = d / (1 - Math.abs(2 * l - 1))
    if (max === r) hue = ((g - b) / d) % 6
    else if (max === g) hue = (b - r) / d + 2
    else hue = (r - g) / d + 4
    hue = (hue * 60 + 360) % 360
  }
  s = Math.min(1, s * saturation); l = Math.max(0.05, Math.min(0.95, l / shade))
  var c = (1 - Math.abs(2 * l - 1)) * s, x = c * (1 - Math.abs((hue / 60) % 2 - 1)), m = l - c / 2
  var rgb = hue < 60 ? [c, x, 0] : hue < 120 ? [x, c, 0] : hue < 180 ? [0, c, x] : hue < 240 ? [0, x, c] : hue < 300 ? [x, 0, c] : [c, 0, x]
  return "#" + rgb.map(function(v) { var t = Math.round((v + m) * 255).toString(16); return t.length < 2 ? "0" + t : t }).join("")
}

function score(text, query) {
  var value = String(text || "").toLowerCase()
  var q = String(query || "").toLowerCase()
  if (q === "") return 1
  var direct = value.indexOf(q)
  if (direct >= 0) return 200 - Math.min(direct, 100)

  var position = 0
  var points = 0
  for (var i = 0; i < q.length; i++) {
    var found = value.indexOf(q.charAt(i), position)
    if (found < 0) return -1
    points += Math.max(1, 20 - (found - position))
    position = found + 1
  }
  return points
}

function search(root, query, mode) {
  var results = []
  var q = String(query || "").trim()
  // A palette shortcut is exact. A typo must never dispatch a different
  // command, a session or an identically named upstream suggestion.
  if ((mode === "all" || mode === "commands") && q.startsWith(">")) {
    const id = q.slice(1).trim()
    const matches = all(root).filter(item => item.id === id)
    return matches.length === 1 ? matches : []
  }
  var lower = q.toLowerCase()

  function add(item, haystack) {
    var rank = score(haystack, q)
    if (rank < 0) return
    item.rank = q && item.id?.toLowerCase() === lower ? 10000 : rank + (item.category === "Current view" ? 5 : 0)
    results.push(item)
  }

  if (mode === "all" || mode === "commands") {
    var commands = all(root)
    for (var i = 0; i < commands.length; i++) {
      var cmd = commands[i]
      add(cmd, cmd.title + " " + cmd.id + " " + cmd.keywords + " " + cmd.category)
    }
  }

  if (mode === "all" || mode === "models") {
    var choices = root.modelsController?.choices || []
    for (var m = 0; m < choices.length; m++) {
      var model = choices[m]
      if (!Names.matches(model, q)) continue
      results.push({
        kind: "model",
        id: model.value,
        title: model.label,
        category: model.route,
        route: model.route,
        iconSource: root.providerIcon(model.providerID),
        value: model.value,
        subtitle: model.value,
        rank: q === model.value ? 10000 : q ? Math.max(1, score(model.keywords, q)) : 1,
        shortcut: ""
      })
    }
  }

  if (mode === "all" || mode === "chats") {
    for (var c = 0; c < root.chatSessions.length && results.length < 200; c++) {
      var chat = root.chatSessions[c]
      add({
        kind: "chat",
        id: chat.id,
        title: chat.title,
        category: "Chats",
        icon: "󰭹",
        value: chat.id,
        shortcut: ""
      }, chat.title + " " + chat.id)
    }
  }

  if (mode === "history") {
    for (var h = root.promptHistory.length - 1; h >= 0 && results.length < 200; h--) {
      var text = root.promptHistory[h]
      add({
        kind: "history",
        id: "history-" + h,
        title: text,
        category: "History",
        icon: "󰋚",
        value: text,
        shortcut: ""
      }, text)
    }
  }

  if (mode === "all") {
    var snippets = root.snippets || []
    for (var s = 0; s < snippets.length && results.length < 200; s++) {
      var snippet = snippets[s]
      if (!snippet || typeof snippet.name !== "string") continue
      add({
        kind: "snippet",
        id: "snippet-" + snippet.name,
        title: "Snippet: " + snippet.name,
        category: "Snippets",
        icon: "󰈙",
        value: String(snippet.text || ""),
        shortcut: ""
      }, snippet.name + " " + snippet.text)
    }
  }

  if (mode === "all" || mode === "commands") {
    var openCommands = root.openCodeCommands || []
    for (var oc = 0; oc < openCommands.length && results.length < 220; oc++) {
      var openCommand = openCommands[oc]
      if (!openCommand || typeof openCommand.name !== "string") continue
      add({
        kind: "opencode-command",
        id: "opencode-command-" + openCommand.name,
        title: "/" + openCommand.name,
        category: "OpenCode",
        icon: "󰆍",
        value: openCommand.name,
        subtitle: openCommand.description || "",
        shortcut: ""
      }, openCommand.name + " " + (openCommand.description || ""))
    }
  }

  if (mode === "all" || mode === "skills") {
    var skills = root.skillList || []
    for (var sk = 0; sk < skills.length && results.length < 240; sk++) {
      var skill = skills[sk]
      if (!skill || typeof skill.name !== "string") continue
      add({
        kind: "skill",
        id: "skill-" + skill.id,
        title: skill.name,
        category: "Skills",
        icon: "󰓎",
        value: String(skill.id),
        subtitle: skill.description || "",
        shortcut: ""
      }, skill.name + " " + (skill.description || ""))
    }
  }

  if (mode === "all" || mode === "agents") {
    var agents = root.agentList || []
    for (var ag = 0; ag < agents.length && results.length < 260; ag++) {
      var agent = agents[ag]
      if (!agent || typeof agent.id !== "string") continue
      add({
        kind: "agent",
        id: "agent-" + agent.id,
        title: agent.name || agent.id,
        category: "Agents",
        icon: "󰚩",
        value: agent.id,
        subtitle: agent.description || "",
        shortcut: ""
      }, (agent.name || "") + " " + agent.id + " " + (agent.description || ""))
    }
  }

  if (mode === "devices") {
    var devices = root.backendDevices || []
    for (var di = 0; di < devices.length && results.length < 80; di++) {
      var device = devices[di]
      if (!device || typeof device.id !== "string") continue
      add({
        kind: "device",
        id: "device-" + device.id,
        title: (device.online ? "● " : "○ ") + (device.name || device.id),
        category: device.kind || "OpenCode",
        icon: "󰒓",
        value: device.id,
        subtitle: (device.local ? "This device" : "Remote") + (device.error ? " · " + device.error : ""),
        shortcut: device.id === root.currentDeviceId ? "current" : ""
      }, (device.name || "") + " " + device.id + " " + (device.kind || ""))
    }
  }

  if (mode === "files") {
    root.searchFilesForPalette(q)
    var files = root.fileResults || []
    for (var f = 0; f < files.length && results.length < 100; f++) {
      var file = files[f]
      if (!file || typeof file.path !== "string") continue
      add({
        kind: "file",
        id: "file-" + file.path,
        title: file.path,
        category: file.type === "directory" ? "Folders" : "Files",
        icon: "󰉋",
        value: file.path,
        entryType: file.type,
        shortcut: ""
      }, file.path)
    }
  }

  results.sort(function(a, b) {
    if (b.rank !== a.rank) return b.rank - a.rank
    var ac = String(a.category || "")
    var bc = String(b.category || "")
    if (ac !== bc) return ac < bc ? -1 : 1
    return String(a.title).toLowerCase() < String(b.title).toLowerCase() ? -1 : 1
  })

  return results.slice(0, 160)
}
