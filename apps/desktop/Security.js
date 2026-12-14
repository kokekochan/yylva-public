.pragma library

// Include dotted palette IDs, slash aliases and old history entries. Pairing
// credentials and command arguments must never enter a saved prompt or draft.
function sensitiveCommand(text) {
  return /^\/(?:setup|chat\.setup|server|mcp|auth|sh|shell|device[.-]add|remote-harness|add)\b/i.test(String(text || "").trim())
}

// Redact common secret shapes before displaying text in the panel. This is a
// display safeguard; the original text is still what the agent receives.

function redact(value) {
  var text = String(value === undefined || value === null ? "" : value)

  text = text.replace(/-----BEGIN [A-Z ]*PRIVATE KEY-----[\s\S]*?-----END [A-Z ]*PRIVATE KEY-----/g, "[redacted private key]")
  text = text.replace(/\b(AKIA|ASIA)[0-9A-Z]{16}\b/g, "[redacted aws key]")
  text = text.replace(/\b(sk|rk)-[A-Za-z0-9_-]{16,}\b/g, "[redacted key]")
  text = text.replace(/\bgh[pousr]_[A-Za-z0-9]{20,}\b/g, "[redacted token]")
  text = text.replace(/\bxox[baprs]-[A-Za-z0-9-]{10,}\b/g, "[redacted token]")
  text = text.replace(/\bBearer\s+[A-Za-z0-9._~+\/-]+=*/gi, "Bearer [redacted]")
  text = text.replace(/((?:["']?)(?:api[_-]?key|access[_-]?key|access[_-]?token|auth[_-]?token|client[_-]?secret|secret[_-]?key|session[_-]?token|refresh[_-]?token|id[_-]?token|secret|password|passwd)(?:["']?)\s*[:=]\s*)(?:"[^"]*"|'[^']*'|[^\s,}]+)/gi, "$1[redacted]")
  return text
}

// Markdown is rendered only for assistant messages, and only after removing
// constructs that can load remote resources or inject markup.
function sanitizeMarkdown(value) {
  var text = String(value === undefined || value === null ? "" : value)
  text = text.replace(/!\[([^\]]*)\]\(([^)]+)\)/g, "[image: $1]")
  text = text.replace(/<[^>]*>/g, "")
  return text
}
