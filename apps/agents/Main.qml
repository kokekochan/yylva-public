import QtQuick
import QtCore
import Quickshell
import Quickshell.Io
import qs.Commons
import "shared" as Shared
import "UsageProjection.js" as Projection
import "UsagePaths.js" as Paths

// Prefer the daemon's usage projection. The existing file collector and sync
// folder are compatibility inputs only while the daemon lacks usage support.
Item {
  id: root
  visible: false

  property var settings: ({})

  Shared.YylvaClient {
    id: yylvaClient
    onConnectionChanged: Qt.callLater(root.daemonUsageChanged)
  }

  readonly property alias client: yylvaClient
  readonly property bool daemonUsageAvailable: yylvaClient.ready && yylvaClient.protocol >= 4 && yylvaClient.hasCapability("usage")
  onDaemonUsageAvailableChanged: Qt.callLater(root.daemonUsageChanged)

  function daemonUsageChanged() {
    if (daemonUsageAvailable) {
      limitsRetry.stop()
      agentIds = []
      refreshDaemonUsage()
    } else {
      rescanAgents()
    }
  }

  readonly property string stateDir: (Quickshell.env("XDG_STATE_HOME")
    || Paths.localPath(StandardPaths.writableLocation(StandardPaths.GenericStateLocation))) + "/omarchy/agents"
  readonly property string configDir: (Quickshell.env("XDG_CONFIG_HOME")
    || Paths.localPath(StandardPaths.writableLocation(StandardPaths.GenericConfigLocation))) + "/omarchy/defaults"
  readonly property string usageDir: stateDir + "/usage"

  UsageSync { id: sync; usage: root }
  readonly property string syncStatusText: sync.syncStatusText

  // ------------------------------------------------------------- discovery

  property var agentIds: []
  property var agents: []
  property int dataRevision: 0

  Process {
    id: listProcess
    running: false
    command: ["find", root.usageDir, "-maxdepth", "1", "-name", "*.json", "-printf", "%f\n"]

    stdout: StdioCollector {
      waitForEnd: true
      onStreamFinished: root.applyAgentListing(text)
    }
  }

  function rescanAgents() {
    if (!daemonUsageAvailable && !listProcess.running) listProcess.running = true
  }

  function applyAgentListing(output) {
    if (daemonUsageAvailable) return
    var ids = []
    var lines = String(output || "").split("\n")
    for (var i = 0; i < lines.length; i++) {
      var name = lines[i].trim()
      if (name.slice(-5) === ".json") ids.push(name.slice(0, -5))
    }
    ids.sort()
    // Same list, same objects: reassigning the model would tear down every
    // FileView just to build identical ones.
    if (JSON.stringify(ids) !== JSON.stringify(agentIds)) agentIds = ids
  }

  Instantiator {
    id: agentInstantiator
    model: root.agentIds

    delegate: Agent {
      required property var modelData
      agentId: modelData
      path: root.usageDir + "/" + modelData + ".json"
      onRecordChanged: root.recordsChanged()
    }

    onObjectAdded: (index, object) => root.rebuildAgents()
    onObjectRemoved: (index, object) => root.rebuildAgents()
  }

  // Each record's FileView follows its file on its own; this catches the ones
  // whose watch was lost when an update replaced the file underneath them.
  function reloadRecords() {
    for (var i = 0; i < agents.length; i++)
      if (agents[i]) agents[i].reload()
  }

  function rebuildAgents() {
    if (daemonUsageAvailable) return
    var result = []
    for (var i = 0; i < agentInstantiator.count; i++) {
      var agent = agentInstantiator.objectAt(i)
      if (agent) result.push(agent)
    }
    agents = result
    recordsChanged()
  }

  function recordsChanged() {
    dataRevision++
    if (daemonUsageAvailable) return
    scheduleLimitsRetry()
    sync.scheduleSync()
  }

  function applyDaemonRecords(records) {
    var result = []
    for (var i = 0; i < records.length; i++) {
      var record = records[i]
      if (!record || !record.id) continue
      result.push({
        agentId: String(record.id),
        record: record,
        path: "",
        reload: function() {}
      })
    }
    agents = result
    dataRevision++
  }

  UsageRefresh {
    id: reports
    client: yylvaClient
    available: root.daemonUsageAvailable
    onReceived: function(records) { root.applyDaemonRecords(records) }
  }
  readonly property bool refreshing: daemonUsageAvailable ? reports.busy : manualRefresh
  readonly property string refreshProblem: daemonUsageAvailable ? reports.problem : externalProblem
  property bool manualRefresh: false
  property string externalProblem: ""

  function refreshDaemonUsage() { reports.request() }

  // A collector that could not reach its limits endpoint at all — typically
  // the seconds after login before the network is up — writes retryAdvised
  // into its record. Honor it with one sooner try instead of waiting out the
  // full refresh interval; a run that reaches the endpoint clears the flag.
  // Only the advising agents rerun, so an outage at one provider does not
  // put every other collector on a 30-second treadmill.
  property var retryAgentIds: []

  Timer {
    id: limitsRetry
    interval: 30000
    repeat: false
    onTriggered: root.runUpdate("limits", root.retryAgentIds)
  }

  function scheduleLimitsRetry() {
    if (daemonUsageAvailable) {
      limitsRetry.stop()
      return
    }
    var advising = []
    for (var i = 0; i < agents.length; i++) {
      var record = agents[i] ? agents[i].record : null
      if (record && record.retryAdvised === true && providerEnabled(String(record.id || "")))
        advising.push(String(record.id))
    }
    retryAgentIds = advising
    if (advising.length > 0) limitsRetry.restart()
    else limitsRetry.stop()
  }

  Component.onCompleted: {
    rescanAgents()
    sync.scheduleSync()
  }

  // Let capability discovery complete before starting an external collector.
  Timer {
    interval: 2000
    onTriggered: if (!root.daemonUsageAvailable) root.runUpdate("normal")
    running: !root.daemonUsageAvailable
    repeat: false
  }

  // -------------------------------------------------------------- refresh

  property int refreshIntervalSec: Math.max(30, Number(setting("refreshIntervalSec", 900)))
  property string pendingUpdateKind: ""

  // A fifteen-minute interval can't catch an account crossing its switch
  // threshold, so while any provider with several accounts has its active one
  // within 15 points of that threshold (80% at the default 95%), the limits
  // are checked every three minutes. Those runs
  // reuse the transcript scans; only the limits probes are new, and any more
  // often than this Anthropic starts refusing them.
  readonly property bool nearLimit: {
    var rev = dataRevision
    for (var i = 0; i < agents.length; i++) {
      var record = agents[i] ? agents[i].record : null
      if (!record || !Array.isArray(record.accounts) || record.accounts.length < 2) continue
      var limits = Array.isArray(record.limits) ? record.limits : []
      var threshold = Number(record.accountSwitch && record.accountSwitch.threshold || 95)
      var from = Math.min(0.8, (threshold - 15) / 100)
      for (var j = 0; j < limits.length; j++)
        if (Number(limits[j] && limits[j].percent) >= from) return true
    }
    return false
  }

  Timer {
    interval: root.nearLimit ? Math.min(180, root.refreshIntervalSec) * 1000 : root.refreshIntervalSec * 1000
    running: !root.daemonUsageAvailable
    repeat: true
    triggeredOnStart: false
    onTriggered: root.runUpdate(root.nearLimit ? "limits" : "normal")
  }

  Process {
    id: updateProcess
    running: false
    // Some hosts signal a failed executable lookup without an exit code.
    onRunningChanged: if (!running) Qt.callLater(function() {
      if (!updateProcess.running && root.manualRefresh) {
        root.manualRefresh = false
        root.externalProblem = "The local usage collector was unavailable."
      }
    })
    onExited: function(code) {
      root.manualRefresh = false
      root.externalProblem = code === 0 ? "" : "The local usage collector was unavailable."
      root.finishUpdate()
    }
  }

  function finishUpdate() {
    if (daemonUsageAvailable) return
    rescanAgents()
    reloadRecords()
    // An update whose records only bumped updatedAt won't emit recordChanged;
    // still pull remote sync snapshots and re-arm any advised limits retry once
    // the reloaded files land, without bumping dataRevision.
    Qt.callLater(function() {
      scheduleLimitsRetry()
      sync.scheduleSync()
    })
    if (pendingUpdateKind !== "") {
      var kind = pendingUpdateKind
      pendingUpdateKind = ""
      runUpdate(kind)
    }
  }

  function updateCommand(kind, agentIds) {
    var command = ["omarchy-agent-usage-update"]
    if (kind === "force") command.push("--force")
    if (kind === "limits") command.push("--limits-only")
    var providers = settings && settings.providers ? settings.providers : {}
    for (var id in providers) {
      if (providers[id] && providers[id].enabled === false) command.push("--except", id)
    }
    if (agentIds) {
      for (var i = 0; i < agentIds.length; i++) command.push(agentIds[i])
    }
    return command
  }

  function runUpdate(kind, agentIds) {
    if (daemonUsageAvailable) {
      refreshDaemonUsage()
      return
    }
    if (kind === "force") {
      manualRefresh = true
      externalProblem = ""
    }
    if (updateProcess.running) {
      // Collapse queued requests to one full rerun; a forced refresh outranks
      // the cheaper kinds it might have been queued behind.
      if (kind === "force" || root.pendingUpdateKind === "") root.pendingUpdateKind = kind
      return
    }
    updateProcess.command = updateCommand(kind, agentIds)
    updateProcess.running = true
  }

  function refresh() { refreshAll(true) }
  function refreshAll(force) { runUpdate(force === true ? "force" : "normal") }

  // Opening the panel wants the numbers that go stale on the wire, not
  // another walk over every transcript on disk — the collectors reuse their
  // recent scans in this mode.
  function refreshLimits() { runUpdate("limits") }

  // ------------------------------------------------------------- providers

  // Merge only visible provider rows. Unsubscribed activity still contributes
  // to the summary, even when it has no active allowance to show.
  readonly property var enabledProviders: {
    var rev = dataRevision
    var aggregateData = sync.configured ? sync.aggregateData : null
    var result = []
    var localIds = {}
    for (var i = 0; i < agents.length; i++) {
      var record = agents[i] ? agents[i].record : null
      if (!record || !record.id) continue
      var id = String(record.id)
      localIds[id] = true
      if (!providerEnabled(id)) continue
      var display = Projection.displayProvider(record, aggregateData)
      if (Projection.providerHasData(display)) result.push(display)
    }
    // An agent that only ever ran on another machine has no local record, but
    // its synced numbers still deserve a tab. Rate limits stay blank — they
    // are per-account and never travel.
    var syncedProviders = aggregateData && aggregateData.providers ? aggregateData.providers : {}
    for (var syncedId in syncedProviders) {
      if (localIds[syncedId] || !providerEnabled(syncedId)) continue
      var stats = syncedProviders[syncedId] || {}
      var syncedDisplay = Projection.displayProvider({ id: syncedId, name: stats.providerName || syncedId }, aggregateData)
      if (Projection.providerHasData(syncedDisplay)) result.push(syncedDisplay)
    }
    return Projection.orderedProviders(result, providerOrder)
  }

  // The panel gives a section only to an agent with a subscription to show:
  // limits, a balance, spend, a plan, or accounts. Local history alone still counts
  // toward the summary, but would leave an empty section.
  readonly property var subscribedProviders: enabledProviders.filter(Projection.providerHasSubscription)

  // ----------------------------------------------------------------- order
  //
  // The panel's agents in the order someone dragged them into, kept beside the
  // usage records. An agent the order doesn't name yet keeps its place after
  // the ones it does.
  readonly property string orderPath: stateDir + "/order.json"
  property var providerOrder: []

  readonly property var panelProviders: Projection.orderedProviders(
    Projection.accountLines(subscribedProviders).concat(localModelLines.filter(localModelAdded)), providerOrder)

  // A line for each coding model set up here or running on a paired
  // machine, built by the panel from the local models service.
  property var localModelLines: []

  // Every coding model set up on this machine gets a line, whether it was set
  // up from the add screen or from the CLI. Paired machines' models are kept
  // here (by host/recipe) so unlinking one takes it off the panel while it
  // keeps running there; the default local target always keeps a line too.
  property var addedLocalModels: []

  function localModelAdded(line) {
    if (line.localModel.host === "") return true
    var target = line.localModel.target
    return addedLocalModels.indexOf(target) >= 0 || (defaultAgent === "local" && target === localDefaultTarget)
  }

  function addLocalModel(target) {
    if (addedLocalModels.indexOf(target) >= 0) return
    saveLocalModels(addedLocalModels.concat([target]))
  }

  // A model taken off the panel, or removed from this machine, is offered
  // on the add screen again.
  function removeLocalModels(targets) {
    var kept = addedLocalModels.filter(function(target) { return targets.indexOf(target) < 0 })
    if (kept.length !== addedLocalModels.length) saveLocalModels(kept)
  }

  function saveLocalModels(targets) {
    addedLocalModels = targets
    addedLocalModelsFile.setText(JSON.stringify(targets) + "\n")
  }

  // Set by the panel, which knows what is running.
  property string localDefaultTarget: ""

  FileView {
    id: addedLocalModelsFile
    path: root.stateDir + "/local-models.json"
    watchChanges: true
    atomicWrites: true
    printErrors: false
    onLoaded: {
      var parsed = []
      try { parsed = JSON.parse(text()) } catch (e) { parsed = [] }
      root.addedLocalModels = Array.isArray(parsed) ? parsed.map(String) : []
    }
    onLoadFailed: root.addedLocalModels = []
    onFileChanged: reload()
  }

  // The local model a default of "local" opens, as `omarchy default agent
  // local <model>` pins it. Empty when none is: it opens the one started last.
  property string localPin: ""

  FileView {
    id: localPinFile
    path: root.configDir + "/local-model"
    watchChanges: true
    printErrors: false
    onLoaded: root.localPin = text().trim()
    onLoadFailed: root.localPin = ""
    onFileChanged: reload()
  }

  function lineId(p) { return Projection.lineId(p) }

  // Moves one agent to a position among the ones shown, and saves the result.
  function moveProvider(id, to) {
    var ids = panelProviders.map(lineId)
    var from = ids.indexOf(id)
    if (from < 0) return
    to = Math.max(0, Math.min(ids.length - 1, to))
    if (from === to) return
    ids.splice(to, 0, ids.splice(from, 1)[0])
    for (var i = 0; i < providerOrder.length; i++)
      if (ids.indexOf(providerOrder[i]) < 0) ids.push(providerOrder[i])
    providerOrder = ids
    orderFile.setText(JSON.stringify(ids) + "\n")
  }

  // The default agent, as `omarchy default agent` keeps it: a harness id, or
  // "local" for the local model. Empty until one is chosen.
  property string defaultAgent: ""

  // The default and the local model pin, read again after they're written.
  function reloadDefaults() {
    defaultAgentFile.reload()
    localPinFile.reload()
  }

  FileView {
    id: defaultAgentFile
    path: root.configDir + "/agent"
    watchChanges: true
    printErrors: false
    onLoaded: root.defaultAgent = text().trim()
    onLoadFailed: root.defaultAgent = ""
    onFileChanged: reload()
  }

  FileView {
    id: orderFile
    path: root.orderPath
    watchChanges: true
    atomicWrites: true
    printErrors: false
    onLoaded: {
      var parsed = []
      try { parsed = JSON.parse(text()) } catch (e) { parsed = [] }
      root.providerOrder = Array.isArray(parsed) ? parsed.map(String) : []
    }
    onFileChanged: reload()
  }

  function providerEnabled(id) {
    if (!settings || !settings.providers || !settings.providers[id]) return true
    return settings.providers[id].enabled !== false
  }

  function setting(name, fallback) {
    var value = settings ? settings[name] : undefined
    return value === undefined || value === null ? fallback : value
  }

  // ---------------------------------------------------------------- format

  function formatTokenCount(n) {
    if (n === undefined || n === null) return I18n.formatNumber(0)
    if (n >= 1e9) return I18n.formatNumber(n / 1e9, 1) + "B"
    if (n >= 1e6) return I18n.formatNumber(n / 1e6, 1) + "M"
    if (n >= 1e3) return I18n.formatNumber(n / 1e3, 1) + "K"
    return I18n.formatNumber(n)
  }

  function modelWordCase(word) {
    if (word === "gpt") return "GPT"
    if (word === "deepseek") return "DeepSeek"
    return word.charAt(0).toUpperCase() + word.slice(1)
  }

  // Model ids arrive hyphenated with the version split across segments
  // (`claude-opus-4-8`, `gpt-5.6-sol`). Rejoin the numeric run into one
  // version and title-case the words around it.
  function friendlyModelName(id) {
    if (!id) return I18n.t("agents.unknownModel")
    var name = String(id).replace(/^claude-/, "").replace(/-\d{8}$/, "")
    var parts = name.split("-")
    var words = []
    var version = []
    for (var i = 0; i < parts.length; i++) {
      var part = parts[i]
      if (part === "") continue
      if (/^\d/.test(part)) {
        version.push(part)
        continue
      }
      if (version.length > 0) {
        words.push(version.join("."))
        version = []
      }
      words.push(modelWordCase(part))
    }
    if (version.length > 0) words.push(version.join("."))
    return words.length > 0 ? words.join(" ") : I18n.t("agents.unknownModel")
  }
}
