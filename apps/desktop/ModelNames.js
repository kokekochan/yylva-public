.pragma library

// Normalize the provider model catalog into stable, human-readable names.
// Request IDs are never rewritten; only labels, regions, and grouping change.

var REGION_NAMES = {
  global: "Global",
  us: "US",
  eu: "EU",
  au: "AU",
  jp: "JP",
  "in": "IN",
  ca: "CA",
  apac: "APAC",
  sa: "SA",
  af: "AF",
  me: "ME"
}

var REGION_ORDER = {
  global: 0,
  us: 1,
  eu: 2,
  au: 3,
  jp: 4,
  "in": 5,
  ca: 6,
  apac: 7,
  sa: 8,
  af: 9,
  me: 10
}

var PROVIDER_PREFIXES = [
  "anthropic.", "moonshotai.", "amazon.", "meta.", "mistral.", "cohere.",
  "ai21.", "deepseek.", "qwen.", "google.", "nvidia.", "openai.",
  "stability.", "writer.", "twelvelabs.", "minimax.", "zai.", "z-ai.",
  "bytedance.", "baidu.", "tencent.", "xai.", "x-ai.", "perplexity."
]

function capitalize(value) {
  var text = String(value || "")
  return text.length ? text.charAt(0).toUpperCase() + text.slice(1) : ""
}

function version(value) {
  return String(value || "").replace(/-/g, ".")
}

function titleWords(value) {
  var text = String(value || "").replace(/[_-]+/g, " ")
  text = text.replace(/\s+/g, " ")
  text = text.replace(/\b([a-z])/g, function(match, letter) { return letter.toUpperCase() })
  return text
    .replace(/\bAi\b/g, "AI")
    .replace(/\bGpt\b/g, "GPT")
    .replace(/\bLlm\b/g, "LLM")
    .replace(/\bAi21\b/g, "AI21")
    .replace(/\bGlm\b/g, "GLM")
    .replace(/\bApi\b/g, "API")
}

function regionInfo(id, rawName) {
  var parts = String(id || "").split(".")
  var first = parts.length > 1 ? parts[0].toLowerCase() : ""
  if (typeof REGION_NAMES[first] === "string" || /^[a-z]{2}(?:-gov)?-[a-z]+-\d+$/.test(first)) {
    return { region: first, rest: parts.slice(1).join(".") }
  }

  var match = /\((Global|US|EU|AU|JP|India|Canada|APAC|IN|CA|SA|AF|ME)\)/i.exec(String(rawName || ""))
  if (match) {
    var key = match[1].toLowerCase()
    var region = key === "india" ? "in" : key === "canada" ? "ca" : key
    return { region: region, rest: String(id || "") }
  }
  return { region: "", rest: String(id || "") }
}

function stripProvider(base) {
  var value = String(base || "")
  var changed = true
  while (changed) {
    changed = false
    for (var i = 0; i < PROVIDER_PREFIXES.length; i++) {
      var prefix = PROVIDER_PREFIXES[i]
      if (value.toLowerCase().indexOf(prefix) === 0) {
        value = value.slice(prefix.length)
        changed = true
      }
    }
  }
  return value
}

function labelForBase(base) {
  var value = String(base || "").toLowerCase()
  var match = null

  if ((match = /^claude-(sonnet|opus|haiku|fable)-([0-9]+(?:[.-][0-9]+)*?)(?:-[0-9]{8})?(?:-v[0-9]+(?::[0-9]+)?)?$/.exec(value)))
    return "Claude " + capitalize(match[1]) + " " + version(match[2])
  if ((match = /^claude-([0-9]+(?:[.-][0-9]+)*?)-(sonnet|opus|haiku|fable)(?:-[0-9]+)?(?:-v[0-9]+(?::[0-9]+)?)?$/.exec(value)))
    return "Claude " + version(match[1]) + " " + capitalize(match[2])
  if ((match = /^claude-([0-9]+(?:[.-][0-9]+)*?)(?:-v[0-9]+(?::[0-9]+)?)?$/.exec(value)))
    return "Claude " + version(match[1])
  if ((match = /^kimi-k([0-9][0-9.]*)(?:-(.+))?$/.exec(value)))
    return "Kimi K" + match[1] + (match[2] ? " " + titleWords(match[2]) : "")
  if ((match = /^ergo-([0-9][0-9.]*)$/.exec(value))) return "Ergo " + match[1]
  if ((match = /^gpt-(.+)$/.exec(value))) return "GPT-" + titleWords(match[1])
  if ((match = /^gemini-(.+)$/.exec(value))) return "Gemini " + titleWords(match[1])
  if ((match = /^grok-(.+)$/.exec(value))) return "Grok " + titleWords(match[1])
  if ((match = /^deepseek-(.+)$/.exec(value))) return "DeepSeek " + titleWords(match[1])
  if ((match = /^qwen-?(.+)$/.exec(value))) return "Qwen " + titleWords(match[1])
  if ((match = /^glm-(.+)$/.exec(value))) return "GLM " + titleWords(match[1])
  if ((match = /^llama-?(.+)$/.exec(value))) return "Llama " + titleWords(match[1])
  if ((match = /^nova-(.+)$/.exec(value))) return "Nova " + titleWords(match[1])
  if ((match = /^mistral-(.+)$/.exec(value))) return "Mistral " + titleWords(match[1])
  if ((match = /^minimax-(.+)$/.exec(value))) return "MiniMax " + titleWords(match[1])
  return titleWords(value)
}

function labelFor(modelID, rawName) {
  var info = regionInfo(modelID, rawName)
  return labelForBase(stripProvider(info.rest))
}

function effortOptions(model) {
  var out = []
  var seen = Object.create(null)
  var list = model && model.variants instanceof Array ? model.variants : []
  for (var i = 0; i < list.length; i++) {
    var entry = list[i]
    var id = entry && typeof entry.id === "string" ? entry.id : ""
    if (id === "" || seen[id]) continue
    seen[id] = true
    out.push({ id: id, label: titleWords(id) })
  }
  return out
}

// A model's author need not be the serving provider. Only an exact provider
// ID can earn a built-in name. Keep a custom gateway's own ID visible even
// when its configured name is identical to a built-in provider.
var PROVIDERS = {
  "amazon-bedrock": "Amazon Bedrock",
  anthropic: "Anthropic",
  openai: "OpenAI",
  "openai-compatible": "OpenAI-compatible",
  opencode: "OpenCode",
  "github-copilot": "GitHub Copilot",
  "google-vertex": "Google Vertex AI",
  google: "Google",
  openrouter: "OpenRouter",
  azure: "Azure",
  xai: "xAI"
}

function providerFor(providerID, reported) {
  var id = String(providerID || "")
  if (!id) return ""
  if (typeof PROVIDERS[id] === "string") return PROVIDERS[id]
  var name = typeof reported === "string" ? reported.trim() : ""
  if (id.startsWith("yylva-chat-")) return name && name !== id ? name : "Chat connection"
  if (!name || name.toLowerCase() === id.toLowerCase()) return id
  return id + " · " + name
}

function routeFor(model, providerNames) {
  if (!model) return ""
  if (model.route) return model.route
  var id = model.providerID
  var provider = providerFor(id, providerNames && providerNames[id])
  var region = regionInfo(model.modelID || model.id, model.name).region
  return [provider, REGION_NAMES[region] || region].filter(Boolean).join(" · ")
}

function displayFor(model, providerNames) {
  if (!model) return ""
  var label = model.label || labelFor(model.modelID || model.id, model.name)
  return [label, routeFor(model, providerNames)].filter(Boolean).join(" · ")
}

function normalize(model, providerName, variant) {
  var id = String(model.id || model.modelID || "")
  var providerID = String(model.providerID || "")
  var info = regionInfo(id, model.name)
  var base = stripProvider(info.rest)
  var label = labelForBase(base) || id
  var regionLabel = REGION_NAMES[info.region] || info.region
  var value = providerID + "/" + id
  var provider = providerFor(providerID, providerName)
  var route = [provider, regionLabel].filter(Boolean).join(" · ")
  var display = label + " · " + route
  return {
    kind: "model",
    providerID: providerID,
    provider: provider,
    modelID: id,
    canonical: providerID + "/" + info.rest,
    label: label,
    region: info.region,
    regionLabel: regionLabel,
    route: route,
    display: display,
    variant: variant || "",
    effortVariants: effortOptions(model),
    value: value,
    rawName: String(model.name || ""),
    tooltip: display + "\n" + value,
    keywords: [display, value, model.name, providerName].join(" ").toLowerCase()
  }
}

function matches(option, query) {
  var q = String(query || "").trim().toLowerCase()
  if (!q) return true
  var keywords = option.keywords || [option.label, option.route, option.value].join(" ").toLowerCase()
  return q.split(/\s+/).every(word => {
    // A region filter such as "US" must not also match the "us" in "Opus".
    if (typeof REGION_NAMES[word] === "string")
      return word === option.region
    return keywords.includes(word)
  })
}

function regionRank(region) {
  return typeof REGION_ORDER[region] === "number" ? REGION_ORDER[region] : 50
}

function visibleRows(rows, query, collapsedProviders) {
  var filtered = []
  var collapsed = collapsedProviders || {}
  var searching = !!String(query || "").trim()
  var header = null
  for (var i = 0; i < rows.length; i++) {
    var row = rows[i]
    if (row.kind === "header") {
      // During a search each route appears once, including collapsed groups.
      header = searching && !row.collapsible ? null : Object.assign({}, row, {
        count: 0,
        collapsed: row.collapsible && !searching && collapsed[row.providerID] === true
      })
    } else if (header && matches(row, query)) {
      if (header.count === 0) filtered.push(header)
      header.count++
      if (!header.collapsed) filtered.push(row)
    }
  }
  return filtered
}

function choices(rows) {
  var seen = Object.create(null)
  return rows.filter(row => {
    if (row.kind !== "model" || seen[row.value]) return false
    seen[row.value] = true
    return true
  })
}

// Build one selectable row per exact wire key. Regional siblings remain
// available for cycling, but are never substitutes for one another.
function buildRows(models, providerNames, recent, variants, query, regionChoices, collapsedProviders) {
  var entries = Object.create(null)
  var regions = Object.create(null)
  var labels = Object.create(null)
  var providers = Object.create(null)
  for (var model of models) {
    if (!model || model.enabled === false || model.disabled === true || model.available === false) continue
    if (model.type && model.type !== "chat") continue
    var id = model.id || model.modelID
    if (typeof model.providerID !== "string" || !model.providerID.trim() || typeof id !== "string" || !id.trim()) continue
    var value = model.providerID + "/" + id
    if (entries[value]) continue
    var variant = typeof variants[value] === "string" ? variants[value] : ""
    var entry = normalize(model, providerNames[model.providerID], variant)
    entries[value] = entry
    var group = regions[entry.canonical] || (regions[entry.canonical] = [])
    group.push(entry)
    labels[entry.display] = (labels[entry.display] || 0) + 1
    if (!providers[entry.providerID]) providers[entry.providerID] = { name: entry.provider, rows: [] }
  }
  for (var canonical of Object.keys(regions)) {
    regions[canonical].sort((a, b) => regionRank(a.region) - regionRank(b.region) || a.value.localeCompare(b.value))
  }

  for (var key of Object.keys(entries)) {
    var item = entries[key]
    if (labels[item.display] > 1) {
      // Dated revisions can normalize to the same label on the same route.
      item.label = item.modelID
      item.display = item.label + " · " + item.route
      item.tooltip = item.display + "\n" + key
    }
    var row = Object.assign({}, item, { variants: regions[item.canonical] })
    entries[key] = row
    providers[row.providerID].rows.push(row)
  }

  var rows = []
  var pinned = []
  var seen = Object.create(null)
  for (var saved of recent) {
    if (!saved) continue
    var savedKey = saved.providerID + "/" + saved.modelID
    // A recent or favorite is only a preference. It cannot add models to
    // this device's catalog or resurrect a disabled route.
    if (!entries[savedKey] || seen[savedKey]) continue
    pinned.push(entries[savedKey])
    seen[savedKey] = true
    if (pinned.length === 6) break
  }
  if (pinned.length) {
    rows.push({ kind: "header", label: "Recent", collapsible: false, collapsed: false, count: pinned.length })
    rows = rows.concat(pinned)
  }

  var ids = Object.keys(providers).sort((a, b) => providers[a].name.localeCompare(providers[b].name))
  for (var providerID of ids) {
    var provider = providers[providerID]
    provider.rows.sort((a, b) => {
      if (a.canonical === b.canonical && regionChoices) {
        var wanted = regionChoices[a.canonical]
        if (wanted === a.value) return -1
        if (wanted === b.value) return 1
      }
      return a.label.localeCompare(b.label) || regionRank(a.region) - regionRank(b.region)
        || a.value.localeCompare(b.value)
    })
    rows.push({ kind: "header", label: provider.name, providerID: providerID,
                collapsible: true, collapsed: false, count: provider.rows.length })
    rows = rows.concat(provider.rows)
  }
  return query || collapsedProviders ? visibleRows(rows, query, collapsedProviders) : rows
}
