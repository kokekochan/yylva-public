.pragma library

// Each action has one target across the panel, command list and shortcuts.
// Alternate actions apply only to the provider currently under the cursor.
var shortcuts = {
  chat: "Alt+C", terminal: "Alt+T", openCode: "Alt+O", picker: "Alt+P",
  refresh: "R", advice: "Alt+Y", instructions: "Alt+I", add: "Alt+A", close: "Esc",
  commands: "Ctrl+K", rename: "F2", moveUp: "Ctrl+↑", moveDown: "Ctrl+↓",
  providerRemove: "Del", providerLaunch: "Enter", providerStar: "Alt+D",
  providerDesktop: "Alt+W", providerSignin: "Alt+R", makeToggle: "Alt+M",
  localUpdate: "Alt+U", localLogs: "Alt+G", localShare: "Alt+S",
  localToggle: "Alt+L", pasteCode: "Alt+V", reopenSignIn: "Alt+B"
}

function label(panel, kind, index) {
  switch (kind) {
  case "commands": return "Find an action"
  case "close": return "Close Agents"
  case "chat": return "Open Yylva chat"
  case "terminal": return "Open Yylva terminal"
  case "openCode": return "Open OpenCode terminal"
  case "picker": return "Choose a coding agent"
  case "instructions": return "Edit agent instructions"
  case "refresh": return "Refresh usage"
  case "advice": return panel.advisor.expanded ? "Hide usage advice" : "Analyze usage with local rules"
  case "adviceRefresh": return panel.advisor.busy ? "Analyzing local usage"
    : panel.advisor.problem ? "Retry local usage analysis" : "Analyze local usage again"
  case "adviceCompare": return "Compare models in the model picker"
  case "adviceDraft": return "Draft a question about this report in a new local chat. Review before sending."
  case "add": return panel.accounts.addStage !== "" ? "Back" : "Add a subscription or model"
  case "pasteCode": return "Paste a sign-in code"
  case "reopenSignIn": return "Reopen browser sign-in"
  case "choice":
    var choice = panel.accounts.signInProviders.find(function(p) { return p.providerId === index })
    if (!choice) return "Other OpenCode provider"
    if (choice.more) return "More " + (choice.group === "provider" ? "providers" : "subscriptions")
    return "Sign in to " + choice.providerName
  case "ownModel":
    var offer = panel.models.ownModelOffers[index]
    return offer ? (offer.pair ? "Pair with " : "Set up ") + offer.name : ""
  case "starter": return "Create " + panel.actions.starterPrompts[index].label
  }

  var p = panel.providers[index]
  if (!p) return ""
  var model = panel.models.localModelState(p.localModel)
  var name = panel.actions.lineName(p)
  switch (kind) {
  case "rename": return "Rename " + name
  case "moveUp": return "Move up " + name
  case "moveDown": return "Move down " + name
  case "providerRemove":
    if (p.localModel && p.localModel.host) return "Unlink " + name
    return (p.localModel ? "Remove " : panel.actions.forgets(p) ? "Sign out of " : "Hide ") + name
  case "providerLaunch": return "Launch " + name
  case "providerStar": return "Set default to " + name
  case "providerDesktop": return "Open desktop app for " + name
  case "providerSignin": return "Sign in again to " + name
  case "makeToggle": return "Show starters for " + name
  case "localUpdate": return "Update " + name
  case "localShare": return (model && model.shared ? "Stop sharing " : "Share ") + name
  case "localToggle":
    var running = model && ["active", "activating"].indexOf(model.unit) >= 0
    return (running ? "Stop " : "Start ") + name
  case "localLogs": return "Show logs for " + name
  }
  if (kind.indexOf("make:") === 0) return "Create " + kind.slice(5) + " with " + name
  return ""
}

function available(panel, rows) {
  var entries = []
  function add(kind, index, line) {
    var name = label(panel, kind, index)
    if (!name) return
    var identity = line ? panel.actions.actionId(line) : index
    if (kind === "ownModel") identity = panel.models.ownModelOffers[index].target
    entries.push({ kind: kind, index: index, label: name, id: kind + "/" + String(identity),
                   shortcut: shortcuts[kind] || "Enter" })
  }
  rows.forEach(function(row) {
    row.forEach(function(target) {
      if (target.kind === "commands" || (target.kind === "adviceRefresh" && panel.advisor.busy)) return
      var index = panel.nav.lineOf(target)
      var provider = index < 0 ? null : panel.providers[index]
      if (target.kind === "choice") {
        var entry = panel.accounts.signInProviders.find(function(p) { return p.providerId === target.index })
        if (entry && !panel.accounts.canChoose(entry)) return
      }
      if (target.kind === "ownModel" && panel.models.ownModelOffers[target.index].shortfall) return
      if (target.kind === "localToggle" && panel.models.localStartBlocked(panel.models.localModelState(provider.localModel))) return
      add(target.kind, target.index, provider)
      if (target.kind === "makeToggle") {
        panel.actions.starterPrompts.forEach(function(prompt) {
          add("make:" + prompt.kind, index, provider)
        })
      }
    })
  })
  if (panel.indexShown) {
    panel.providers.forEach(function(line, index) {
      if (index > 0) add("moveUp", index, line)
      if (index + 1 < panel.providers.length) add("moveDown", index, line)
    })
  }
  if (panel.accounts.addStage === "") {
    add("openCode", 0)
    add("picker", 0)
    add("close", 0)
  }
  return entries
}

function accelerator(panel, rows, key, providerIndex) {
  var shortcut = "Alt+" + String.fromCharCode(key)
  return available(panel, rows).find(function(item) {
    var line = panel.nav.lineOf(item)
    return item.shortcut === shortcut && (line < 0 || providerIndex === line)
  })
}
