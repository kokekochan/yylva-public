.pragma library

// Shared display counters and the optional file-based collector adapter.
// The native daemon handles its own synchronization. Preserve the old
// snapshot format and allowlist public counters when exporting a record.
.import "UsageProjection.js" as Projection

function cloneValue(value, fallback) {
  if (value === undefined || value === null) return fallback
  try {
    return JSON.parse(JSON.stringify(value))
  } catch (e) {
    return fallback
  }
}


function dateString(date) {
  var y = date.getFullYear()
  var m = String(date.getMonth() + 1).padStart(2, "0")
  var d = String(date.getDate()).padStart(2, "0")
  return y + "-" + m + "-" + d
}

function recentDateStrings() {
  var result = []
  for (var offset = 6; offset >= 0; offset--) {
    var date = new Date()
    date.setDate(date.getDate() - offset)
    result.push(dateString(date))
  }
  return result
}

function emptyTokenBucket() {
  return { inputTokens: 0, outputTokens: 0, cacheReadInputTokens: 0, cacheCreationInputTokens: 0 }
}

// Device-scoped stats add up across machines; account-scoped stats
// (Fireworks' billing API) are replicas of the same upstream truth on
// every synced device, so the widest value wins — summing them would
// double every token per machine.
function combineNumber(additive, current, value) {
  return additive ? Projection.numberValue(current) + Projection.numberValue(value) : Math.max(Projection.numberValue(current), Projection.numberValue(value))
}

function combineObjectNumbers(additive, target, source) {
  if (!source) return
  for (var key in source) target[key] = combineNumber(additive, target[key], source[key])
}

// Keep every ledger on screen, but count replicated counters only once in
// the rotating headline. As in the daemon, account reports take precedence
// over device observations for that provider.
function summaryProviders(providers, today) {
  var fresh = providers.filter(function(p) { return !p.statsStale })
  var accounts = Object.create(null)
  for (var p of fresh) if (p.scope === "account") accounts[p.providerId] = true
  var snapshots = []
  for (var p of fresh) {
    if (accounts[p.providerId] && p.scope !== "account") continue
    var sameDay = !p.statsAt || dateString(new Date(p.statsAt)) === today
    var rows = Object.create(null)
    rows[p.providerId] = {
      scope: p.scope, recentDays: p.recentDays, modelUsage: p.modelUsage,
      todayTotalTokens: sameDay ? p.todayTotalTokens : undefined,
      todayPrompts: sameDay && p.hasPromptStats ? p.todayPrompts : undefined,
      todaySessions: sameDay && p.hasPromptStats ? p.todaySessions : undefined
    }
    snapshots.push({ providers: rows })
  }
  return Object.values(aggregateSnapshots(snapshots, String).providers)
}

function aggregateSnapshots(snapshots, safeDeviceId) {
  var dates = recentDateStrings()
  var devices = {}
  var providers = Object.create(null)

  function providerAcc(id) {
    if (providers[id]) return providers[id]
    var recentByDay = Object.create(null)
    for (var d = 0; d < dates.length; d++) recentByDay[dates[d]] = 0
    providers[id] = {
      providerId: id,
      providerName: "",
      ready: false,
      hasLocalStats: false,
      hasPromptStats: false,
      todayPrompts: 0,
      todaySessions: 0,
      todayTotalTokens: 0,
      todayTokensByModel: ({}),
      recentByDay: recentByDay,
      totalPrompts: 0,
      totalSessions: 0,
      activeDays: 0,
      activeDates: ({}),
      modelUsage: Object.create(null),
      devices: ({})
    }
    return providers[id]
  }

  for (var i = 0; i < snapshots.length; i++) {
    var snapshot = snapshots[i]
    var device = safeDeviceId(snapshot.deviceId || "device")
    devices[device] = true
    var snapshotProviders = snapshot.providers || {}
    for (var providerId in snapshotProviders) {
      var stats = snapshotProviders[providerId] || {}
      var acc = providerAcc(String(providerId))
      acc.devices[device] = true
      if (stats.providerName && acc.providerName === "") acc.providerName = String(stats.providerName)
      acc.ready = acc.ready || stats.ready === true
      acc.hasLocalStats = acc.hasLocalStats || stats.hasLocalStats !== false
      // Snapshots from before the field existed only came from agents that
      // count prompts, so a missing value reads as true.
      acc.hasPromptStats = acc.hasPromptStats || stats.hasPromptStats !== false
      var additive = String(stats.scope || "device") !== "account"
      acc.todayPrompts = combineNumber(additive, acc.todayPrompts, stats.todayPrompts)
      acc.todaySessions = combineNumber(additive, acc.todaySessions, stats.todaySessions)
      acc.todayTotalTokens = combineNumber(additive, acc.todayTotalTokens, stats.todayTotalTokens)
      acc.totalPrompts = combineNumber(additive, acc.totalPrompts, stats.totalPrompts)
      acc.totalSessions = combineNumber(additive, acc.totalSessions, stats.totalSessions)
      // Active days overlap between machines, so union the dates rather than
      // summing counts. Snapshots written before activeDates existed only
      // carry a count; the widest one stands in for them.
      var activeDates = Array.isArray(stats.activeDates) ? stats.activeDates : []
      for (var ad = 0; ad < activeDates.length; ad++) acc.activeDates[String(activeDates[ad])] = true
      acc.activeDays = Math.max(acc.activeDays, Projection.numberValue(stats.activeDays))
      combineObjectNumbers(additive, acc.todayTokensByModel, stats.todayTokensByModel || {})

      var recent = Array.isArray(stats.recentDays) ? stats.recentDays : []
      for (var r = 0; r < recent.length; r++) {
        var day = recent[r] || {}
        var date = String(day.date || "")
        if (acc.recentByDay[date] !== undefined)
          acc.recentByDay[date] = combineNumber(additive, acc.recentByDay[date], day.totalTokens ?? day.messageCount)
      }

      var usage = stats.modelUsage || {}
      for (var modelId in usage) {
        var bucket = acc.modelUsage[modelId]
        if (!bucket) bucket = acc.modelUsage[modelId] = emptyTokenBucket()
        combineObjectNumbers(additive, bucket, usage[modelId] || {})
      }
    }
  }

  var outProviders = Object.create(null)
  for (var id in providers) {
    var acc = providers[id]
    var recentDays = []
    for (var di = 0; di < dates.length; di++) recentDays.push({ date: dates[di], messageCount: acc.recentByDay[dates[di]] || 0 })
    var providerDevices = Object.keys(acc.devices).sort()
    outProviders[id] = {
      providerId: acc.providerId,
      providerName: acc.providerName,
      ready: acc.ready || providerDevices.length > 0,
      hasLocalStats: acc.hasLocalStats,
      hasPromptStats: acc.hasPromptStats,
      todayPrompts: acc.todayPrompts,
      todaySessions: acc.todaySessions,
      todayTotalTokens: acc.todayTotalTokens,
      todayTokensByModel: acc.todayTokensByModel,
      recentDays: recentDays,
      totalPrompts: acc.totalPrompts,
      totalSessions: acc.totalSessions,
      activeDays: Math.max(acc.activeDays, Object.keys(acc.activeDates).length),
      modelUsage: acc.modelUsage,
      deviceCount: providerDevices.length,
      devices: providerDevices
    }
  }

  return {
    schemaVersion: 1,
    updatedAt: new Date().toISOString(),
    updatedAtMs: Date.now(),
    deviceCount: Object.keys(devices).length,
    devices: Object.keys(devices).sort(),
    providers: outProviders
  }
}

// Snapshots keep the field names older Omarchy versions wrote, so a fleet
// of machines on mixed versions still merges cleanly in both directions.
function providerSnapshot(record) {
  return {
    providerId: String(record.id),
    providerName: String(record.name || record.id),
    ready: record.ready === true,
    hasLocalStats: record.hasLocalStats !== false,
    hasPromptStats: record.hasPromptStats !== false,
    scope: String(record.scope || "device"),
    todayPrompts: Projection.numberValue(record.todayPrompts),
    todaySessions: Projection.numberValue(record.todaySessions),
    todayTotalTokens: Projection.numberValue(record.todayTotalTokens),
    todayTokensByModel: cloneValue(record.todayTokensByModel, ({})),
    recentDays: cloneValue(record.recentDays, []),
    totalPrompts: Projection.numberValue(record.totalPrompts),
    totalSessions: Projection.numberValue(record.totalSessions),
    activeDays: Projection.numberValue(record.activeDays),
    activeDates: cloneValue(record.activeDates, []),
    modelUsage: cloneValue(record.modelUsage, ({}))
  }
}
