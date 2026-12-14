.pragma library

var gateways = [
  { id: "openai-compatible", name: "OpenAI-compatible" },
  { id: "anthropic", name: "Anthropic" },
  { id: "hermes", name: "Hermes" },
  { id: "openclaw", name: "OpenClaw" },
  { id: "dot", name: "Dot" }
]

// The helper is the authority for URL, model, key and file validation. Keep
// its key-free wire shape separate from the desktop's saved preferences.
function shape(value, fields) {
  return !!value && typeof value === "object" && !Array.isArray(value)
    && Object.keys(value).length === fields.length
    && fields.every(field => Object.prototype.hasOwnProperty.call(value, field))
}

function digest(value) {
  return typeof value === "string" && /^[0-9a-f]{64}$/.test(value)
}

function destination(op, selection) {
  const values = {kind: selection.kind, model: selection.model}
  for (const field of ["provider_id", "service_id", "base_url", "project"])
    if (selection[field]) values[field] = selection[field]
  if (op === "save" && values.project && selection.digest) values.digest = selection.digest
  return values
}

function validProfile(p) {
  if (!shape(p, ["kind", "model", "service_id", "provider_id", "base_url", "display_name",
      "has_key", "project", "digest"])) return false
  if (![p.model, p.service_id, p.provider_id, p.base_url, p.display_name].every(s => typeof s === "string")
      || !p.model || !p.provider_id || !p.display_name || typeof p.has_key !== "boolean") return false
  if (p.project === null ? p.digest !== null : typeof p.project !== "string" || !p.project || !digest(p.digest))
    return false
  if (p.kind === "managed") return !p.base_url && !p.has_key && !!p.service_id
    && !p.provider_id.toLowerCase().startsWith("yylva-chat-")
  return gateways.some(o => o.id === p.kind) && !p.service_id && !!p.base_url
    && /^yylva-chat-[a-f0-9]{32}$/.test(p.provider_id)
}

function validResult(op, data) {
  if (op === "preview") {
    const p = data?.preview
    return shape(data, ["ok", "preview"]) && shape(p, ["project", "digest", "text"])
      && typeof p.project === "string" && !!p.project && typeof p.text === "string" && !!p.text && digest(p.digest)
  }
  if (!shape(data, ["ok", "profile"])) return false
  if (data.profile === null) return op === "show" || op === "clear"
  return op !== "clear" && validProfile(data.profile)
}

// Never display arbitrary subprocess diagnostics, stdout or a rejected input.
function errorHint(value) {
  const hints = [
    ["Private chat settings", "Check ownership and permissions on your private Yylva settings."],
    ["Use an HTTPS", "Use HTTPS or numeric loopback. Remove URL credentials, parameters and fragments."],
    ["Enter a key for", "Enter a key for this destination. Saved keys stay with the original connection."],
    ["Enter a key without", "Enter a key of up to 4096 characters without spaces or control characters."],
    ["Use a separate key", "Use a separate key for a different endpoint."],
    ["Enter a model", "Use a valid model ID of up to 256 characters."],
    ["Choose an existing", "Choose a provider and model from this device."],
    ["Choose a local project", "Use an absolute project path. Home, hidden and sensitive directories stay private."],
    ["Choose a project with", "Select a project with a regular, readable AGENTS.md up to 32 KiB."],
    ["Remove the saved credential", "Remove credentials from the project before previewing it."],
    ["AGENTS.md must", "AGENTS.md must contain readable UTF-8 text."],
    ["Safe AGENTS.md", "Safe AGENTS.md preview is unavailable on this platform."],
    ["AGENTS.md changed", "AGENTS.md changed. Preview it again before saving."],
    ["Preview AGENTS.md", "Preview AGENTS.md again for this project and connection."],
    ["Chat settings changed", "The connection changed. Reload setup before saving."],
    ["Expected one chat", "Check the connection fields and shorten the input."]
  ]
  return hints.find(row => typeof value === "string" && value.startsWith(row[0]))?.[1]
    || "Could not read or update private chat settings."
}
