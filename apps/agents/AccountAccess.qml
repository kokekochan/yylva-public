import QtQuick
import Quickshell
import Quickshell.Io
import qs.Commons
import qs.Commons as Commons

Item {
  id: root
  required property var panel
  visible: false
  readonly property var usage: panel.usage

  // Provider selection and login progress follow the host's account tool.
  // Browser handoff may temporarily hide the popup. Keep this controller
  // outside its lazily loaded page so the login can still complete.
  readonly property var signInProviders: [
    { providerId: "claude", providerName: "Claude", group: "subscription" },
    { providerId: "codex", providerName: "Codex", group: "subscription" },
    { providerId: "grok", providerName: "Grok", group: "subscription" },
    { providerId: "agy", providerName: "Gemini", group: "subscription" },
    { providerId: "muse", providerName: "Muse", group: "subscription", printsPage: true },
    { providerId: "cursor", providerName: "Cursor", group: "subscription" },
    { providerId: "copilot", providerName: "Copilot", group: "subscription", limitsElsewhere: true },
    { providerId: "more-subscriptions", providerName: Commons.I18n.t("agents.more"), group: "subscription", more: "moreSubscriptions" },
    { providerId: "fireworks", providerName: "Fireworks", group: "provider" },
    { providerId: "opencode", providerName: "OpenCode", group: "provider", printsPage: true },
    { providerId: "openrouter", providerName: "OpenRouter", group: "provider" },
    { providerId: "more-providers", providerName: Commons.I18n.t("agents.more"), group: "provider", more: "moreProviders" },
    // Behind More: providers whose usage Omarchy reads, so their keys can be
    // checked before they're saved in OpenCode.
    // Monthly coding plans: OpenCode Go, on the same OpenCode sign-in as the
    // pay-as-you-go tile, and those that sign in with a key; then DeepSeek,
    // which charges per use.
    { providerId: "opencode-go", providerName: "OpenCode Go", group: "moreSubscriptions", iconId: "opencode", signsInAs: "opencode" },
    { providerId: "minimax", providerName: "MiniMax", group: "moreSubscriptions" },
    { providerId: "synthetic", providerName: "Synthetic", group: "moreSubscriptions" },
    { providerId: "zai", providerName: "Z.ai", group: "moreSubscriptions" },
    { providerId: "deepseek", providerName: "DeepSeek", group: "moreProviders" },
    { providerId: "kimi", providerName: "Kimi", group: "", terminalLogin: true, limitsElsewhere: true }
  ]
  readonly property int addColumns: panel.panelContent && panel.panelContent.width < Style.space(600) ? 2 : 4
  // The More list's last row, which hands any other provider to OpenCode.
  readonly property string otherInOpenCode: "opencode-other"

  // China installs only offer providers reachable in mainland China in the
  // add picker; signInProviders keeps the full set so existing sign-ins and
  // re-authentication continue to work.
  property string region: "global"
  readonly property bool isChinaRegion: region === "cn"

  FileView {
    id: regionFile
    path: Quickshell.env("OMARCHY_REGION_FILE") || "/etc/omarchy/region"
    watchChanges: true
    printErrors: false
    onLoaded: root.region = String(text() || "").trim() || "global"
    onLoadFailed: root.region = "global"
    onFileChanged: reload()
  }

  readonly property var cnGroupIds: ({
    subscription: ["minimax", "zai", "kimi"],
    provider: ["deepseek"],
    moreSubscriptions: [],
    moreProviders: []
  })

  // The More list a More tile opened: its group's providers, and for pay as
  // you go, OpenCode's own sign-in for the rest.
  property string addMore: ""
  readonly property var moreChoices: addGroup(addMore).concat(addMore === "moreProviders"
    ? [{ providerId: otherInOpenCode, providerName: Commons.I18n.t("agents.moreInOpenCode"), opencode: true }] : [])

  function addGroup(group) {
    if (isChinaRegion) {
      var ids = cnGroupIds[group] || []
      var out = []
      for (var i = 0; i < ids.length; i++) {
        var match = signInProviders.find(function(p) { return p.providerId === ids[i] })
        if (match) out.push(match)
      }
      return out
    }
    return signInProviders.filter(function(p) { return p.group === group })
  }

  readonly property bool cliInstalling: addStage === "running" && addPhase === "get" && !addFetched

  property string addStage: ""
  onAddStageChanged: {
    if (addStage !== "running") {
      addCode = ""
      addUrl = ""
      addPasteHint = ""
      addNeedsPaste = false
      addKeyEntry = false
    }
    panel.nav.resetKeys()
  }
  property string addProvider: ""
  property var addChecks: ({})
  property string addStatus: ""
  property string addCode: ""
  property string addUrl: ""
  property bool addNeedsPaste: false
  // What to paste, when the sign-in says: Gemini's code, an API key.
  property string addPasteHint: ""
  // An API key is the whole sign-in, with no browser login to speak of.
  property bool addKeyEntry: false
  property bool addCheckingCode: false
  property string addResult: ""
  // The CLI's own download, when it isn't installed yet: the first sign-in
  // installs it before the browser opens.
  property bool addDownloading: false
  property real addRateBytes: 0
  property string addInstallStage: ""
  property double addInstallStartedMs: 0
  property real addInstallFill: 0
  // Where a sign-in is, as a setup flow: getting the CLI, then signing in.
  property string addPhase: ""
  // When the download ends its bar fills to the end before the sign-in takes
  // its place, so one that took a second still reads as done, not skipped.
  property bool addFetched: false
  property string addHeldStatus: ""
  Timer {
    id: addFetchTimer
    interval: Style.duration(450)
    onTriggered: root.beginSignIn(root.addHeldStatus)
  }

  function beginSignIn(status) {
    addFetchTimer.stop()
    addFetched = false
    addStatus = status
    addDownloading = false
    addRateBytes = 0
    addInstallStage = ""
    addInstallFill = 0
    addPhase = "signin"
  }
  property bool addReauth: false
  // Signing in takes over the hero: the provider's mark and name, with what's
  // being set up below, from naming through sign-in or failure.
  readonly property bool setupShown: (addStage === "name" || addStage === "running" || addStage === "error") && addProviderEntry !== null
  readonly property var addProviderEntry: {
    for (var i = 0; i < signInProviders.length; i++)
      if (signInProviders[i].providerId === addProvider) return signInProviders[i]
    return null
  }
  // Claude only needs a code pasted back when its page shows one, so the
  // field waits behind a link until then.
  readonly property bool pasteLinkShown: addProvider === "claude" && !addNeedsPaste && !addDownloading && !addCheckingCode
  // Whether the sign-in in progress opened a private window, so reopening its
  // page does too.
  property bool addPrivate: false

  function probeAccounts() {
    if (!checkProcess.running) checkProcess.running = true
  }

  function canChoose(entry) {
    if (!entry) return false
    var state = addChecks[entry.signsInAs || entry.providerId] || ""
    return !!entry.more || !!entry.terminalLogin || !!entry.opencode || state !== ""
  }

  function addAccount() {
    if (addStage === "running") return
    addProvider = ""
    addReauth = false
    addStage = "pick"
    addChecks = ({})
    probeAccounts()
    // A package upgrade may have brought new models to set up.
    if (panel.models.localModelsService) panel.models.localModelsService.refreshLocal()
  }

  function chooseAddProvider(id) {
    var tile = signInProviders.find(function(p) { return p.providerId === id })
    if (tile && tile.more) {
      addMore = tile.more
      addStage = "more"
      return
    }
    if (id === otherInOpenCode) {
      openOpenCodeLogin()
      return
    }
    if (tile && tile.terminalLogin) {
      openTerminalLogin(tile.providerId)
      return
    }
    if (tile && tile.signsInAs) id = tile.signsInAs
    if (!canChoose(tile)) return
    var state = addChecks[id]
    addProvider = id
    if (state === "additional") addStage = "name"
    else startAdd("")
  }

  function beginAdd(providerId, isPrivate, isReauth, command) {
    if (addProcess.running) return
    addProvider = providerId
    addPrivate = isPrivate
    addStatus = Commons.I18n.t("agents.starting")
    addCode = ""
    addUrl = ""
    // Claude's login usually finishes on its own once the browser hands back
    // to it. When its page shows a code instead, its prompt for it has no
    // newline to read it by, so the field stays a link away the whole time.
    addNeedsPaste = false
    addPasteHint = ""
    addKeyEntry = false
    addCheckingCode = false
    addDownloading = false
    addRateBytes = 0
    addInstallStage = ""
    addInstallStartedMs = 0
    addInstallFill = 0
    addPhase = ""
    addFetched = false
    addFetchTimer.stop()
    addReauth = isReauth
    addResult = ""
    addStage = "running"
    addProcess.command = command
    addProcess.running = true
    panel.focusKeys()
  }

  function startAdd(label) {
    beginAdd(addProvider, (addChecks[addProvider] || "") === "additional", false,
      ["omarchy-agent-account-add", "--events", addProvider].concat(label !== "" ? [label] : []))
  }

  function cancelAdd() {
    // The More list steps back to the add screen it came from.
    if (addStage === "more") {
      addStage = "pick"
      return
    }
    if (addProcess.running) addProcess.signal(15)
    addFetchTimer.stop()
    addCheckingCode = false
    addProvider = ""
    addReauth = false
    addStage = ""
    panel.focusKeys()
  }

  // Every other provider OpenCode signs in to, in its own picker.
  function openOpenCodeLogin() {
    panel.dismiss()
    Util.execArgv(["omarchy-launch-floating-terminal-with-presentation",
                   'omarchy-install-ai-cli opencode && opencode auth login && { [[ -n $(omarchy-default-agent) ]] || omarchy-default-agent --select opencode; }'])
  }

  function openTerminalLogin(id) {
    panel.dismiss()
    if (id === "kimi") {
      Util.execArgv(["omarchy-launch-floating-terminal-with-presentation",
                     'omarchy-install-ai-cli kimi && kimi login && { omarchy-shell omarchy.agents showAgent kimi true >/dev/null 2>&1 || true; } && { omarchy-agent-launcher kimi || true; } && { omarchy-agent-usage-update --force kimi || true; } && { [[ -n $(omarchy-default-agent) ]] || omarchy-default-agent --select kimi; }'])
    }
  }

  function submitPaste(code) {
    if (!addProcess.running || code.trim() === "") return
    addProcess.write(code.trim() + "\n")
    addNeedsPaste = false
    if (!addKeyEntry) addCheckingCode = true
    panel.focusKeys()
  }

  // The add command's own lines are tagged; everything else is the CLI
  // talking, and only two things in it matter here: a code to confirm in the
  // browser (Grok, Muse, OpenCode), and an invitation to paste one back (Claude).
  function handleAddLine(line) {
    if (addStage !== "running") return
    var text = String(line).replace(/\u001b\[[0-9;]*m/g, "")
    var tagged = text.match(/^@@omarchy (status|progress|paste|key|done|error) (.*)$/)
    if (tagged) {
      if (tagged[1] === "paste" || tagged[1] === "key") {
        addPasteHint = tagged[2]
        addNeedsPaste = true
        addKeyEntry = tagged[1] === "key"
        addCheckingCode = false
      } else if (tagged[1] === "progress") {
        var parts = tagged[2].split(" ")
        var done = Number(parts[0]) || 0
        var total = Number(parts[1]) || 0
        var stage = parts[3] || ""
        var now = Date.now()
        if (addPhase !== "get") {
          addInstallStartedMs = now
          addInstallFill = 0
          panel.nowMs = now
        }
        addInstallStage = stage
        addRateBytes = Number(parts[2]) || 0
        addDownloading = true
        addPhase = "get"
        addInstallFill = Math.max(addInstallFill, panel.format.cliInstallProgress(stage, done, total, addInstallStartedMs, now))
      } else if (tagged[1] === "status") {
        // A download's progress follows its status at once; any other
        // status is the sign-in's, held while a finished download's bar fills.
        if (addPhase === "get" && !addFetched) {
          addFetched = true
          addHeldStatus = tagged[2]
          addFetchTimer.restart()
        } else if (addFetched) {
          addHeldStatus = tagged[2]
        } else {
          beginSignIn(tagged[2])
        }
      } else {
        addFetchTimer.stop()
        addFetched = false
        addDownloading = false
        addCheckingCode = false
        addResult = tagged[2]
        // A sign-in that finishes goes straight back to the page, where the
        // account shows once its limits arrive.
        addStage = tagged[1] === "done" ? "" : tagged[1]
        if (tagged[1] === "done") {
          panel.actions.setProviderShown(addProvider, true)
          addProvider = ""
          addReauth = false
          usage.refreshLimits()
          // Nothing to show yet means the sign-in is what counts as set up.
          if (usage.enabledProviders.length === 0 && !checkProcess.running) {
            addChecks = ({})
            checkProcess.running = true
          }
        }
        panel.focusKeys()
      }
      return
    }
    // On a line of its own, or after OpenCode's "Enter code:".
    var code = text.match(/(?:^|code:)\s*([A-Z0-9]{4}-[A-Z0-9]{4})\s*$/)
    if (code) addCode = code[1]
    if (/paste code/i.test(text)) {
      addCheckingCode = false
      addNeedsPaste = true
    }
    var url = text.match(/(https:\/\/\S+)/)
    if (url && addUrl === "") {
      addUrl = url[1]
      if (addProviderEntry && addProviderEntry.printsPage) reopenSignIn()
    }
  }

  // The field takes the keys from here, so the cursor lets go of the links.
  function openPasteField() {
    addCheckingCode = false
    addNeedsPaste = true
    panel.nav.cursorActive = false
  }

  function reopenSignIn() {
    if (addUrl === "") return
    Util.execArgv(addPrivate ? ["omarchy-launch-browser", "--private", addUrl] : ["omarchy-launch-browser", addUrl])
  }

  // Only the agents `omarchy-agent-account-add` signs in get the link; any
  // other agent's sign-in trouble stays text, with its own help to follow.
  function supportsSignIn(p) {
    for (var i = 0; i < signInProviders.length; i++)
      if (p && signInProviders[i].providerId === p.providerId) return !signInProviders[i].limitsElsewhere
    return false
  }

  // A lapsed or missing sign-in is something you can fix from here; any other
  // trouble is only reported.
  function needsSignIn(item) {
    if (item && item.providerId && !supportsSignIn(item)) return false
    return signedOut(item)
  }

  // Whether its sign-in has lapsed, whether or not it can be fixed from here.
  function signedOut(item) {
    var status = String(item && item.usageStatusText || "")
    return status === "Sign-in expired" || status === "Waiting for auth"
  }

  // Sign an account that's already here in again, following along in the
  // add view just like adding one.
  function signInAgain(p, account) {
    if (!supportsSignIn(p) || addStage === "running") return
    beginAdd(p.providerId, !!account && account.primary !== true, true,
      ["omarchy-agent-account-add", "--events", "--reauth",
        account && account.primary !== true ? String(account.id) : ":primary", p.providerId])
  }

  readonly property bool probing: checkProcess.running
  Process {
    id: checkProcess
    running: false
    command: ["omarchy-agent-account-add", "--check"]
    stdout: SplitParser {
      onRead: function(line) {
        var parts = String(line).trim().split(" ")
        if (parts.length !== 2) return
        var checks = Object.assign({}, root.addChecks)
        checks[parts[0]] = parts[1]
        root.addChecks = checks
      }
    }
  }

  Process {
    id: addProcess
    running: false
    stdinEnabled: true
    stdout: SplitParser { onRead: function(line) { root.handleAddLine(line) } }
    onExited: {
      if (root.addStage === "running") {
        root.addCheckingCode = false
        root.addResult = Commons.I18n.t("agents.signInUnfinished")
        root.addStage = "error"
        panel.focusKeys()
      }
    }
  }
}
