import QtQuick
import Quickshell
import Quickshell.Io
import Quickshell.Wayland
import qs.Commons
import qs.Commons as Commons

Item {
  id: root
  required property var panel
  visible: false
  readonly property var usage: panel.usage
  readonly property var providers: panel.providers

  // Row position and display names can change during an asynchronous
  // refresh. Account actions always refer to the specific account ID.
  function actionId(line) {
    return JSON.stringify([line.source, line.providerId, line.account ? line.account.id : line.accountId,
      line.account ? line.account.email : line.accountName, line.localModel ? line.localModel.target : null])
  }

  property var deleteTarget: null
  function requestDelete(i) {
    if (i >= 0 && removable(providers[i])) deleteTarget = providers[i]
  }

  // What omarchy agent account remove takes to sign a line out: the
  // provider, and for an agent with accounts, the line's own or, where it has
  // only the one, the login this machine started with. Empty for a line with
  // no sign-in of its own.
  readonly property var signOutProviders: ["agy", "claude", "codex", "copilot", "cursor", "deepseek", "fireworks", "grok", "minimax", "muse", "opencode", "openrouter", "synthetic", "zai"]
  function signOutArgs(line) {
    if (!line || line.localModel || signOutProviders.indexOf(line.providerId) < 0) return []
    if (line.account) return [line.providerId, String(line.account.id)]
    return ["claude", "codex", "grok"].indexOf(line.providerId) >= 0 ? [line.providerId, "primary"] : [line.providerId]
  }

  function forgets(line) {
    return signOutArgs(line).length > 0
  }

  // A local model's line goes back to the add screen; the default's hands
  // the default on, since the default always has its line, and stays when
  // no other line could take it. A setup can't be stopped while it installs
  // what it runs in.
  function removable(line) {
    if (!line) return false
    if (line.localModel) {
      var model = panel.models.localModelState(line.localModel)
      if (model && model.panelSetup && ["failed", "waiting"].indexOf(model.install.phase) < 0) return false
      return !opensByDefault(line) || !!defaultSuccessor(line)
    }
    return true
  }

  function opensByDefault(line) {
    return !!line && !!line.localModel && usage.defaultAgent === "local" && line.localModel.target === panel.models.localDefaultTarget
  }

  // The highest line but this one that can be the default.
  function defaultSuccessor(line) {
    return usage.panelProviders.find(function(other) {
      return usage.lineId(other) !== usage.lineId(line) && defaultIdFor(other) !== ""
    }) || null
  }

  // Signs the line out through omarchy agent account remove, which hides
  // the agent once its last sign-in is gone; a line with no sign-in of its
  // own is only hidden. A model on this machine is removed from it,
  // download and all, and a paired machine's is unlinked, still running
  // there; the add screen offers either again.
  function confirmDelete() {
    var asked = deleteTarget
    deleteTarget = null
    if (!asked) return
    var target = usage.panelProviders.find(function(line) { return actionId(line) === actionId(asked) })
    if (!target || !removable(target) || lineName(target) !== lineName(asked)) return
    if (target.localModel) {
      // The default's line hands the default to the highest line left that
      // can take it, as if its star were pressed.
      if (opensByDefault(target)) {
        var next = defaultSuccessor(target)
        if (!next) return
        makeDefault(next, next.account || null)
      }
      var model = panel.models.localModelState(target.localModel)
      // One on this machine keeps its line, removing, until it's gone, and
      // the listing written again then says it's no longer installed, which
      // takes it off the panel. A setup the service still owns has nothing
      // on disk: a failure is forgotten, and one waiting its turn dropped.
      if (model && !model.panelSetup) {
        Util.execArgv(["bash", "-c", 'omarchy-models remove "$1"; omarchy-models refresh --quiet', "remove", model.recipe])
        return
      }
      if (model && model.install.phase === "failed") panel.models.localModelsService.dismissSetupFailure()
      else if (model) panel.models.localModelsService.unqueueSetup(model.recipe)
      usage.removeLocalModels([target.localModel.target])
      return
    }
    var args = signOutArgs(target)
    // Copilot signs out only inside a session of its own, in a terminal.
    if (target.providerId === "copilot") {
      Util.execArgv(["omarchy-launch-floating-terminal-with-presentation", "omarchy-agent-account-remove --yes --agent copilot"])
      panel.dismiss()
      return
    }
    if (args.length > 0) {
      Util.execArgv(["bash", "-c", 'out=$(omarchy-agent-account-remove --yes --agent "${@:2}" </dev/null 2>&1) || omarchy-notification-send -u critical -g 󰚩 --image "$(omarchy-agent-logo "$2")" "$1" "$out"',
                     "remove-account", Commons.I18n.t("agents.removeFailed").arg(lineName(target))].concat(args))
      return
    }
    setProviderShown(target.providerId, false)
  }

  // Hides an agent from the panel, or shows a hidden one again, as signing in
  // to it does. The sign-in commands ask for this through showAgent, so the
  // change is made here, one at a time, on the settings as they are now.
  function setProviderShown(id, shown) {
    if (!panel.bar || !panel.bar.shell || !panel.bar.shell.updateEntryInline || id === "") return
    var current = panel.settings && panel.settings.providers && panel.settings.providers[id]
    if (shown && (!current || current.enabled !== false)) return
    var next = JSON.parse(JSON.stringify(panel.settings || {}))
    if (!next.providers) next.providers = {}
    next.providers[id] = Object.assign({}, next.providers[id] || {}, { enabled: shown })
    panel.bar.shell.updateEntryInline(panel.moduleName, next)
  }

  // A few ways into making Omarchy your own, handed to the default agent. The
  // prompts live in omarchy-agent-make.
  readonly property var starterPrompts: [
    { label: Commons.I18n.t("agents.theme"), kind: "theme" },
    { label: Commons.I18n.t("agents.plugin"), kind: "plugin" },
    { label: Commons.I18n.t("agents.app"), kind: "app" },
    { label: Commons.I18n.t("agents.game"), kind: "game" }
  ]
  // Two across, so a label in a long language still fits its tile.
  readonly property int starterColumns: 2

  // A local model that's running, and a coding model that's set up but
  // stopped, which takes a task too: opening the agent on it starts it first.
  readonly property bool localModelRunning: Object.keys(panel.models.localModels).some(function(id) {
    return panel.models.localModels[id] && panel.models.localModels[id].kind === "text" && panel.models.localModels[id].unit === "active" && panel.models.localModels[id].sub_state === "running"
  })
  readonly property bool localModelStopped: Object.keys(panel.models.localModels).some(function(id) {
    return panel.models.localModels[id] && panel.models.localModels[id].kind === "text" && panel.models.localModels[id].unit === "inactive"
  })

  // The starters only show once something can take the task: a local model
  // that's running or stopped, or a signed-in subscription with a coding agent
  // of its own. A model still downloading or loading doesn't count yet.
  readonly property bool starterAgentReady: localModelRunning || localModelStopped || providers.some(function(p) {
    return harnessFor(p) !== "" && !panel.accounts.signedOut(p)
  })
  readonly property bool starterShown: panel.indexShown && starterAgentReady

  function startPrompt(kind) {
    panel.dismiss()
    Util.execArgv(["omarchy-agent-make", kind])
  }

  function renameAccount(p, account, label) {
    if (!p || !account) return
    Util.execArgv(["omarchy-agent-account-rename", p.providerId, String(account.id), label])
  }

  // A line's name: the agent's, and its account's when it's one of several.
  function lineName(line) {
    if (!line) return ""
    if (line.localModel) return line.localModel.host ? line.providerName + " " + line.localModel.host : line.providerName
    var account = line.account ? String(line.account.label || line.account.id || "") : ""
    return [line.providerName, account, line.reportLabel].filter(Boolean).join(" ")
  }

  // Show the starter actions only on the active provider row.
  property int makesOpenIndex: -1

  function openMakes(index) {
    makesOpenIndex = index
    Qt.callLater(function() { panel.nav.pointAt("make:" + starterPrompts[0].kind, index) })
  }

  // The desktop app a subscription has, when it's installed: the terminal
  // button starts the coding agent, this opens the app, which keeps its own
  // sign-in.
  readonly property var desktopApps: ({
    claude: "com.anthropic.Claude",
    codex: "chatgpt",
    cursor: "cursor",
    grok: "grok-bot",
    grokbot: "grok-bot",
    hermes: "hermes-desktop",
    opencode: "ai.opencode.desktop"
  })

  function desktopFor(provider) {
    var id = provider && desktopApps[provider.providerId]
    if (typeof id !== "string" || !DesktopEntries.applications.values.length) return null
    return DesktopEntries.byId(id)
  }

  // Focuses the app's window when it's open, else launches it.
  function launchDesktop(provider) {
    var entry = desktopFor(provider)
    if (!entry) return
    panel.dismiss()
    var id = entry.id.toLowerCase()
    var startupClass = String(entry.startupClass || "").toLowerCase()
    for (var win of ToplevelManager.toplevels.values) {
      var appId = win.appId.toLowerCase()
      // ChatGPT also uses the Codex app id. The harness lives in a terminal
      // with its own id (org.omarchy.codex), which must never claim this.
      if (!win.parent && appId && (appId === id || appId === startupClass || (id === "chatgpt" && appId === "codex"))) {
        win.activate()
        return
      }
    }
    Util.execArgv(["uwsm-app", "--", "gtk-launch", entry.id + ".desktop"])
  }

  // Starts a line's agent, or has it make `kind` when one is given, first
  // switching to the line's account when it isn't the one in use.
  function runLine(line, kind) {
    if (!launches(line)) return
    var command = [kind ? "omarchy-agent-make" : "omarchy-agent"]
    if (line.localModel) command.push("--local-model", line.localModel.target)
    else if (opensInAgent(line)) command.push("--provider", line.providerId)
    else command.push("--agent", harnessFor(line))
    if (kind) command.push(kind)
    if (command[1] === "--agent" && line.account && !line.account.active)
      command = ["bash", "-c", 'omarchy-agent-account-use "$1" "$2" >/dev/null && exec "${@:3}"',
                 "run-line", line.providerId, String(line.account.id)].concat(command)
    Util.execArgv(command)
    panel.dismiss()
  }

  function useAccount(p, account) {
    if (!p || !account || account.active) return
    Util.execArgv(["omarchy-agent-account-use", p.providerId, String(account.id)])
  }

  // The coding agent made for each subscription, by usage provider id. A
  // provider with none of its own (Z.ai, DeepSeek…) gets no terminal button:
  // which harness to point at it is the user's choice.
  readonly property var harnesses: ({
    agy: "agy",
    claude: "claude",
    codex: "codex",
    copilot: "copilot",
    cursor: "cursor-agent",
    deepseek: "dsh",
    devin: "devin",
    grok: "grok",
    hermes: "hermes",
    kimi: "kimi",
    muse: "muse",
    opencode: "opencode",
    qwen: "qwen"
  })

  function harnessFor(provider) {
    return provider && harnesses[provider.providerId] ? harnesses[provider.providerId] : ""
  }

  // The providers whose key or plan the panel saves in OpenCode open there,
  // on the model they've used most.
  readonly property var keyProviders: ["fireworks", "openrouter", "deepseek", "minimax", "synthetic", "zai"]

  function opensInAgent(provider) {
    return !!provider && keyProviders.indexOf(provider.providerId) >= 0
  }

  // Local models offer a direct launch only after startup completes.
  function launches(provider) {
    if (provider && provider.localModel) return panel.models.localRunning(provider.localModel)
    return harnessFor(provider) !== "" || opensInAgent(provider)
  }

  // What choosing this agent as the default writes: its harness, OpenCode for
  // a provider that runs there, or "local" for models on hardware you own.
  // Empty for one that can't be the default.
  function defaultIdFor(provider) {
    if (!provider) return ""
    if (provider.providerId === "local") return "local"
    if (opensInAgent(provider)) return "opencode"
    return harnessFor(provider)
  }

  function isDefault(provider) {
    var id = defaultIdFor(provider)
    return id !== "" && usage.defaultAgent === id
  }

  // The star: the agent becomes the default without opening, and with several
  // accounts the one starred becomes the one sessions use.
  function makeDefault(provider, account) {
    var id = defaultIdFor(provider)
    if (id === "") return
    // A local model's star pins it as the one the default opens.
    if (provider.localModel) {
      if (starred(provider, null)) return
      selectLocalDefault(provider.localModel.target)
      return
    }
    if (account && !account.active) useAccount(provider, account)
    if (usage.defaultAgent === id) return
    usage.defaultAgent = id
    selectDefault.command = ["omarchy-default-agent", "--select", id]
    selectDefault.running = true
  }

  // Filled on the default agent, and with several accounts on the one in use.
  function starred(provider, account) {
    if (provider && provider.localModel) return isDefault(provider) && provider.localModel.target === panel.models.localDefaultTarget
    return isDefault(provider) && (!account || account.active === true)
  }

  // Choosing a default from a star. The star fills at once, and once the
  // choice is saved the default is read back, so one the command refused
  // (an agent whose CLI isn't installed here) doesn't stay starred.
  Process {
    id: selectDefault
    onExited: {
      usage.reloadDefaults()
    }
  }

  function selectLocalDefault(target) {
    usage.defaultAgent = "local"
    usage.localPin = target
    selectDefault.command = ["omarchy-default-agent", "--select", "local", target]
    selectDefault.running = true
  }
}
