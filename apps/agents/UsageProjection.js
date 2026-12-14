.pragma library
.import "UsageLimits.js" as Limits

// Map the daemon's compatibility records to account rows. This adapter does
// no collection. Quotas, balances and account identities are always local.

// The panel gives a section only to an agent with a subscription to show:
// limits, a balance, spend, a plan, or accounts. Local history alone still counts
// toward the summary, but would leave an empty section.
function providerHasSubscription(p) {
  return (p.limits && p.limits.length > 0) || (p.accounts && p.accounts.length > 0)
    || !!p.balance || !!p.spend || p.tierLabel !== "" || !!p.usageStatusText
}

// The active account can carry a copy of the provider's limits. Keep
// overlapping records once, without losing additional provider windows.
function accountLimits(account, parent) {
  var rows = Array.isArray(account) ? account.slice() : []
  if (!Array.isArray(parent) || !parent.length) return rows
  if (!rows.length) return parent
  parent.forEach(function(raw) {
    var extra = Limits.windowFor(raw)
    if (!extra) return
    var duplicate = rows.findIndex(function(existing) {
      var row = Limits.windowFor(existing)
      return row && row.title === extra.title && row.percent === extra.percent
        && (!row.resetAt || !extra.resetAt || row.resetAt === extra.resetAt)
        && (row.used < 0 || extra.used < 0 || row.used === extra.used)
        && (row.limit < 0 || extra.limit < 0 || row.limit === extra.limit)
        && (!row.unit || !extra.unit || row.unit === extra.unit)
    })
    if (duplicate < 0) rows.push(raw)
    else {
      var merged = Object.assign({}, raw, rows[duplicate])
      // An account copy can omit known facts by sending null or empty strings.
      if (Limits.amount(merged.limit) < 0 && extra.limit >= 0) merged.limit = extra.limit
      if (Limits.amount(merged.used) < 0 && extra.used >= 0) merged.used = extra.used
      if (!merged.unit && extra.unit) merged.unit = extra.unit
      if (!Limits.timestampMs(merged.resetsAt || merged.resets_at) && extra.resetAt) merged.resetsAt = extra.resetAt
      rows[duplicate] = merged
    }
  })
  return rows
}

function accountLines(list) {
  var out = []
  list.forEach(function(provider) {
    var accounts = provider.accounts || []
    if (!accounts.length) {
      out.push(provider)
      return
    }
    var owner = accounts.findIndex(function(a) { return provider.accountId && a.id === provider.accountId })
    if (owner < 0) owner = Math.max(0, accounts.findIndex(function(a) { return a.active === true }))
    accounts.forEach(function(account, index) {
      var selected = index === owner
      var multiple = accounts.length > 1
      var parent = selected ? provider : {}
      out.push(Object.assign({}, provider, {
        lineId: multiple ? provider.providerId + "/" + (account.email || account.id) : provider.providerId,
        account: multiple ? account : null,
        accountId: String(account.id || parent.accountId || ""),
        accountName: String(account.email || parent.accountName || ""),
        reportLabel: multiple ? "" : String(account.label || ""),
        accounts: [],
        limits: accountLimits(account.limits, parent.limits),
        // A failed source refresh ages the entire report, including inactive accounts.
        limitsStale: account.stale === true || account.limitsStale === true || provider.limitsStale === true,
        limitsFetchedAt: Limits.timestampMs(account.limitsFetchedAt || account.fetchedAt) || provider.limitsFetchedAt,
        tierLabel: String(account.plan || account.tierLabel || parent.tierLabel || ""),
        balance: balanceValue(account.balance) || parent.balance || null,
        spend: spendValue(account.spend, account.recentDays) || parent.spend || null,
        recentDays: account.recentDays || parent.recentDays || [],
        resetCredits: account.resetCredits || parent.resetCredits || null,
        usageStatusText: String(account.usageStatusText || parent.usageStatusText || ""),
        authHelpText: String(account.authHelpText || parent.authHelpText || "")
      }))
    })
  })

  // Distinguish two source reports for the same provider. Leave established
  // ordering keys intact for installations with one report per account.
  var counts = Object.create(null)
  out.forEach(function(row) { counts[lineId(row)] = (counts[lineId(row)] || 0) + 1 })
  return out.map(function(row) {
    if (counts[lineId(row)] === 1) return row
    return Object.assign({}, row, {
      lineId: JSON.stringify([row.source, lineId(row), row.accountId]),
      reportLabel: [row.source, row.reportLabel || (!row.account && row.accountId)].filter(Boolean).join(" · ")
    })
  })
}

function lineId(p) {
  return p.lineId || p.providerId
}

// Where each line was put, and the ones never moved after them in the
// order they arrive.
function orderedProviders(list, order) {
  var rank = function(p) {
    var i = order.indexOf(lineId(p))
    if (i < 0) i = order.indexOf(p.providerId)
    return i < 0 ? order.length : i
  }
  var lines = list.map(function(p, at) { return { p: p, at: at } })
  lines.sort(function(a, b) { return rank(a.p) - rank(b.p) || a.at - b.at })
  return lines.map(function(line) { return line.p })
}

function numberValue(value) {
  var n = Limits.amount(value)
  return Number.isSafeInteger(n) && n > 0 ? n : 0
}

// All-time keeps a quiet day from hiding an agent; today's counts admit a
// machine whose only source is history.jsonl, which knows nothing older. A
// signed-in agent with a plan shows before its first numbers arrive, so a
// lapsed sign-in still has somewhere to say so.
function providerHasData(p) {
  return numberValue(p.totalPrompts) > 0 || numberValue(p.totalSessions) > 0
    || numberValue(p.activeDays) > 0 || numberValue(p.todayPrompts) > 0
    || numberValue(p.todaySessions) > 0 || numberValue(p.todayTotalTokens) > 0
    || (p.limits && p.limits.length > 0)
    || (p.accounts && p.accounts.length > 0) || !!p.balance || !!p.spend
    || p.tierLabel !== "" || !!p.usageStatusText
}

// A prepaid agent's credit ledger. Like rate limits, the balance is
// per-account and never merged across devices.
function balanceValue(raw) {
  if (!raw || typeof raw !== "object") return null
  var remaining = Limits.amount(raw.remaining)
  if (remaining < 0) return null
  return {
    remaining: remaining,
    funded: Limits.amount(raw.funded),
    spent: Limits.amount(raw.spent),
    currency: String(raw.currency || "").trim(),
    estimated: raw.estimated === true
  }
}

// Do not label an old report with the current date. Some local collectors
// give the end of the series only in their last recentDays entry.
function spendThrough(raw, recentDays) {
  var value = raw.through
  if ((value == null || value === "") && raw.utc !== true && recentDays?.length)
    value = recentDays[recentDays.length - 1]?.date
  if (typeof value !== "string" || !/^\d{4}-\d{2}-\d{2}$/.test(value)) return ""
  var day = new Date(value + "T12:00:00Z")
  return isFinite(day.getTime()) && day.toISOString().slice(0, 10) === value ? value : ""
}

// A pay-as-you-go agent's spend over the last 30 days, or this month's
// against the monthly cap when the account has one. Per-account, like
// the balance.
function spendValue(raw, recentDays) {
  if (!raw || typeof raw !== "object") return null
  var amount = Limits.amount(raw.amount)
  if (amount < 0) return null
  var through = spendThrough(raw, recentDays)
  // Keep gaps in place so missing observations cannot shift other dates.
  var days = through && Array.isArray(raw.days) ? raw.days.slice(-30).map(Limits.amount) : []
  return {
    amount: amount,
    cap: Limits.amount(raw.cap),
    currency: String(raw.currency || "").trim(),
    days: days,
    // The last day's date, and whether the days are UTC ones: Fireworks
    // counts in UTC, the estimates in local days.
    through: through,
    utc: raw.utc === true,
    // Counted from this machine's sessions, not rated by the provider.
    estimated: raw.estimated === true
  }
}

function displayProvider(record, aggregateData) {
  var stats = aggregateData && aggregateData.providers && aggregateData.providers[String(record.id)]
  var synced = !!stats
  var deviceCount = synced ? Number(stats.deviceCount || aggregateData.deviceCount || 0) : 0

  return {
    providerId: String(record.id),
    source: String(record.source || ""),
    // Synced counters are already combined. Multiple rows can carry the
    // same aggregate, just as two sources can report the same account.
    scope: synced || record.scope === "account" ? "account" : "device",
    statsStale: !synced && record.stale === true,
    statsAt: Limits.timestampMs(synced ? aggregateData.updatedAt : record.fetchedAt || record.updatedAt),
    accountId: String(record.accountId || record.account_id || ""),
    providerName: String(record.name || record.id),
    ready: record.ready === true || synced,
    usageStatusText: String(record.usageStatusText || ""),
    authHelpText: String(record.authHelpText || ""),

    // Rate limits and balances stay per-account and are never merged
    // across devices.
    limits: Array.isArray(record.limits) ? record.limits : [],
    limitsStale: record.limitsStale === true || record.stale === true,
    limitsFetchedAt: Limits.timestampMs(record.limitsFetchedAt || record.fetchedAt),
    tierLabel: String(record.tierLabel || record.plan || ""),
    accountName: String(record.accountName || ""),
    // Every subscription account's own limits, once there's more than one.
    accounts: Array.isArray(record.accounts) ? record.accounts.filter(function(a) { return !!a && typeof a === "object" }) : [],
    accountSwitch: record.accountSwitch || ({ threshold: 95 }),
    // Codex's free full resets of its rate limits, when it has any.
    resetCredits: record.resetCredits || null,
    balance: balanceValue(record.balance),
    spend: spendValue(record.spend, record.recentDays),

    todayPrompts: synced ? numberValue(stats.todayPrompts) : numberValue(record.todayPrompts),
    todaySessions: synced ? numberValue(stats.todaySessions) : numberValue(record.todaySessions),
    todayTotalTokens: synced ? numberValue(stats.todayTotalTokens) : numberValue(record.todayTotalTokens),
    todayTokensByModel: synced ? (stats.todayTokensByModel || ({})) : (record.todayTokensByModel || ({})),
    recentDays: synced ? (stats.recentDays || []) : (record.recentDays || []),
    totalPrompts: synced ? numberValue(stats.totalPrompts) : numberValue(record.totalPrompts),
    totalSessions: synced ? numberValue(stats.totalSessions) : numberValue(record.totalSessions),
    activeDays: synced ? numberValue(stats.activeDays) : numberValue(record.activeDays),
    modelUsage: synced ? (stats.modelUsage || ({})) : (record.modelUsage || ({})),
    hasLocalStats: synced ? (stats.hasLocalStats !== false) : (record.hasLocalStats !== false),
    hasPromptStats: synced ? (stats.hasPromptStats !== false) : (record.hasPromptStats !== false),

    syncEnabled: synced,
    syncDeviceCount: deviceCount,
    syncUpdatedAt: aggregateData && aggregateData.updatedAt ? aggregateData.updatedAt : ""
  }
}
