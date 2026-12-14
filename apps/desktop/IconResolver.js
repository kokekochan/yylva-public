.pragma library

// The Rust icon map has priority. Keep offline fallbacks inside the plugin.
var localIcons = {
  codex: "icons/openai.svg",
  bedrock: "icons/bedrock.svg",
  amazon: "icons/bedrock.svg",
  google: "icons/google.svg",
  meta: "icons/meta.svg",
  mistral: "icons/mistral.svg",
  openai: "icons/gpt.svg",
  moonshotai: "icons/moonshot.svg",
  kimi: "icons/moonshot.svg",
  anthropic: "icons/claude.svg",
  claude: "icons/claude.svg"
}

function vendorFor(providerID, modelID) {
  var provider = String(providerID || "").toLowerCase()
  var id = String(modelID || "").toLowerCase()
  if (provider === "amazon-bedrock") {
    if (id.indexOf("anthropic") >= 0) return "anthropic"
    if (id.indexOf("moonshot") >= 0 || id.indexOf("kimi") >= 0) return "moonshotai"
    if (id.indexOf("openai") >= 0) return "openai"
    if (id.indexOf("google") >= 0 || id.indexOf("gemini") >= 0) return "google"
    if (id.indexOf("meta") >= 0 || id.indexOf("llama") >= 0) return "meta"
    if (id.indexOf("mistral") >= 0) return "mistral"
    if (id.indexOf("deepseek") >= 0) return "deepseek"
    if (id.indexOf("qwen") >= 0) return "qwen"
    if (id.indexOf("nvidia") >= 0) return "nvidia"
    if (id.indexOf("cohere") >= 0) return "cohere"
    if (id.indexOf("ai21") >= 0) return "ai21"
    if (id.indexOf("stability") >= 0) return "stability"
    if (id.indexOf("amazon") >= 0 || id.indexOf("nova") >= 0 || id.indexOf("titan") >= 0) return "amazon"
    return "amazon"
  }
  if (provider === "openai") return "openai"
  if (provider === "opencode") return "opencode"
  if (provider === "google" || provider === "google-vertex") return "google"
  if (provider === "moonshotai" || provider === "moonshot") return "moonshotai"
  if (provider === "xai") return "xai"
  if (provider === "amazon" || provider === "bedrock") return "amazon"
  return provider
}

function iconFor(providerID, modelID) {
  var vendor = vendorFor(providerID, modelID)
  return Object.prototype.hasOwnProperty.call(localIcons, vendor) ? localIcons[vendor] : ""
}

function iconForModel(model) {
  if (!model) return ""
  return iconFor(model.providerID, model.modelID || model.id)
}

function iconForProvider(providerID) {
  return iconFor(providerID, "")
}
