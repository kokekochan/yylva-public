.pragma library

// The daemon projects normalized fractions. The local collector can also
// supply a plain percent (42), an ISO time, or a Unix timestamp in seconds.
function timestampMs(value) {
  if (value === undefined || value === null || value === "") return 0
  var numeric = Number(value)
  if (isFinite(numeric)) return numeric > 0 ? (numeric < 1e11 ? numeric * 1000 : numeric) : 0
  var parsed = Date.parse(String(value))
  return isFinite(parsed) && parsed > 0 ? parsed : 0
}

function amount(value) {
  if (typeof value !== "number" && typeof value !== "string") return -1
  if (typeof value === "string" && !/^(?:\d+\.?\d*|\.\d+)(?:e[+-]?\d+)?$/i.test(value.trim())) return -1
  var result = Number(value)
  return isFinite(result) && result >= 0 ? result : -1
}

// Keep each original window or model label. In particular, "5h" and "30m"
// are separate limits even when both belong to the same session.
function titleFor(label, title) {
  var name = String(label || "").trim()
  var context = String(title || "").trim()
  if (!name) return context || "Limit"
  if (!context || name.toLowerCase().includes(context.toLowerCase())) return name
  if (context.toLowerCase().includes(name.toLowerCase())) return context
  return context + " · " + name
}

function windowFor(entry) {
  if (!entry || typeof entry !== "object") return null
  var used = amount(entry.used)
  var limit = amount(entry.limit)
  var fraction = amount(entry.percent)
  var unit = String(entry.unit || "").trim()
  // Counts disambiguate a legacy whole percent from a fractional overage.
  // A cap by itself is evidence of capacity, not of consumption.
  if (used >= 0 && limit > 0) fraction = used / limit
  else if (used >= 0 && /^(%|percent|percentage)$/i.test(unit)) fraction = used / 100
  else if (used >= 0 && /^(ratio|fraction)$/i.test(unit)) fraction = used
  else if (fraction > 1) fraction /= 100
  if (!isFinite(fraction)) fraction = -1
  if (fraction < 0 && used < 0 && limit <= 0) return null
  var title = String(entry.title || entry.label || entry.name || "")
  return {
    title: titleFor(entry.label || entry.name, entry.title),
    scoped: /^.+ (?:Session|Weekly|Monthly)$/i.test(title),
    percent: fraction,
    used: used,
    limit: limit,
    unit: unit,
    resetAt: timestampMs(entry.resetsAt || entry.resets_at)
  }
}

function windows(provider) {
  // Repeater exposes nested arrays as QVariantList. It implements map but
  // does not satisfy Array.isArray, unlike the daemon's JSON array.
  var list = provider?.limits
  if (!list || typeof list.map !== "function") return []
  return list.map(windowFor).filter(function(row) { return row !== null })
}

// Do not invent a zero reading after a reset. Keep the last reading on
// screen and stop using it for the tray alarm until fresh data arrives.
function bindingWindow(provider, nowMs) {
  var best = null
  windows(provider).forEach(function(window) {
    if (window.scoped || window.percent < 0 || (window.resetAt && window.resetAt <= nowMs)) return
    if (!best || window.percent > best.percent) best = window
  })
  return best
}

function percentText(fraction) {
  if (!(fraction >= 0)) return ""
  var value = fraction * 100
  if (value > 0 && value < 0.1) return "<0.1%"
  if (value < 100 && value > 99.9) return ">99.9%"
  return Math.round(value * 10) / 10 + "%"
}

function quantity(value) {
  if (value === Math.floor(value)) return value.toLocaleString(Qt.locale(), "f", 0)
  return String(value)
}

function amountText(window) {
  if (!window) return ""
  if (/^(%|percent|percentage)$/i.test(window.unit)) {
    if (window.percent >= 0) return ""
    return window.used >= 0 ? quantity(window.used) + "% used" : "Limit " + quantity(window.limit) + "%"
  }
  var unit = window.unit ? " " + window.unit : ""
  if (window.used >= 0) {
    var cap = window.limit > 0 ? " / " + quantity(window.limit) : ""
    return quantity(window.used) + cap + unit
  }
  return window.limit > 0 ? "Limit " + quantity(window.limit) + unit : ""
}
