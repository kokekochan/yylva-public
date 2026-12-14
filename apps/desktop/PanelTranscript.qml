import QtQuick
import "ModelNames.js" as ModelNames
import "Security.js" as Security

// Redacted, bounded view of the session transcript and tool activity.
QtObject {
  id: logic
  required property var root

  function trimMessages() {
    while (root.messageModel.count > 300) root.messageModel.remove(0)
  }

  function updateUsage(info) {
    if (!info) return
    var tokens = info.tokens || {}
    var cache = tokens.cache || {}
    var total = Number(tokens.input || 0) + Number(tokens.output || 0) + Number(tokens.reasoning || 0)
      + Number(cache.read || 0) + Number(cache.write || 0)
    var cost = Number(info.cost || 0)
    var parts = []
    if (cost > 0) parts.push("$" + cost.toFixed(cost >= 1 ? 2 : 3))
    if (total > 0) parts.push(logic.formatTokens(total) + " tok")
    root.usageText = parts.join(" · ")
  }

  function formatTokens(value) {
    var number = Number(value || 0)
    if (number >= 1000000) return (number / 1000000).toFixed(1) + "M"
    if (number >= 1000) return (number / 1000).toFixed(1) + "k"
    return String(Math.round(number))
  }

  function cleanText(value) {
    var text = Security.redact(value)
    return text.replace(/\u001b\[[0-?]*[ -/]*[@-~]/g, "")
      .replace(/[\x00-\x08\x0B\x0C\x0E-\x1F\x7F]/g, "")
      .replace(/\r/g, "")
  }

  function clip(value) {
    var text = logic.cleanText(value)
    return text.length > 20000 ? text.substring(0, 20000) + "\n…" : text
  }

  function clipTool(value) {
    var text = logic.cleanText(value)
    var lines = text.split("\n")
    var out = []
    for (var i = 0; i < lines.length && i < 6; i++) {
      var line = lines[i]
      out.push(line.length > 220 ? line.substring(0, 220) + "…" : line)
    }
    var result = out.join("\n")
    if (lines.length > 6) result += "\n…"
    return result.length > 1400 ? result.substring(0, 1400) + "…" : result
  }

  function imageEntry(file) {
    if (!file || typeof file !== "object") return null
    var uri = typeof file.uri === "string" ? file.uri : ""
    if (uri === "" && typeof file.data === "string" && file.data !== "") {
      var mime = typeof file.mime === "string" ? file.mime : "image/png"
      uri = "data:" + mime + ";base64," + file.data
    }
    if (uri === "" && file.source && typeof file.source.uri === "string") uri = file.source.uri
    if (uri === "") return null
    var image = uri.indexOf("data:image/") === 0
      || /^file:.*\.(png|jpe?g|webp|gif|bmp|svg)(\?.*)?$/i.test(uri)
      || /^https?:.*\.(png|jpe?g|webp|gif|bmp|svg)(\?.*)?$/i.test(uri)
    if (!image) return null
    return { uri: uri, name: String(file.name || file.description || "image") }
  }

  function messageImages(message) {
    var out = []
    var seen = {}
    function add(file) {
      var entry = logic.imageEntry(file)
      if (!entry || seen[entry.uri]) return
      seen[entry.uri] = true
      out.push(entry)
    }
    var files = message && message.files instanceof Array ? message.files : []
    for (var i = 0; i < files.length; i++) add(files[i])
    var parts = message && message.content instanceof Array ? message.content : []
    for (var j = 0; j < parts.length; j++) {
      var part = parts[j]
      if (!part) continue
      if (part.type === "image" || part.type === "file" || part.type === "media") add(part)
    }
    return out.slice(0, 8)
  }

  function openImagePreview(uri) {
    root.previewImageUri = String(uri || "")
  }

  // ListModel exposes a nested image list as a child model. Comparing its
  // plain fields avoids serializing the QObject or assigning an array to
  // an existing list role with setProperty().
  function sameImages(current, images) {
    if ((current?.count ?? current?.length ?? 0) !== images.length) return false
    for (var i = 0; i < images.length; i++) {
      var previous = current.get ? current.get(i) : current[i]
      if (previous?.uri !== images[i].uri || previous?.name !== images[i].name) return false
    }
    return true
  }

  function toolSummary(name, input) {
    var tool = String(name || "tool")
    var summary = tool
    if (input) {
      if (typeof input.command === "string") summary = tool + ": " + input.command.split("\n")[0]
      else if (typeof input.filePath === "string") summary = tool + ": " + input.filePath
      else if (typeof input.path === "string") summary = tool + ": " + input.path
      else if (typeof input.query === "string") summary = tool + ": " + input.query
      else {
        var keys = Object.keys(input)
        if (keys.length > 0) summary = tool + " " + JSON.stringify(input).substring(0, 180)
      }
    }
    summary = logic.cleanText(summary).replace(/\s+/g, " ").trim()
    return summary.length > 160 ? summary.substring(0, 157) + "…" : summary
  }

  function toolContent(state) {
    if (!state) return ""
    if (state.status === "error" && state.error) return logic.clipTool(root.api.errorMessage(state.error, 0))
    var content = state.content || []
    var chunks = []
    for (var i = 0; i < content.length; i++) {
      if (content[i] && content[i].type === "text" && typeof content[i].text === "string") chunks.push(content[i].text)
    }
    return logic.clipTool(chunks.join("\n"))
  }

  function hashText(value) {
    var text = String(value === undefined || value === null ? "" : value)
    var hash = 2166136261
    for (var i = 0; i < text.length; i++) {
      hash ^= text.charCodeAt(i)
      if (Math.imul) hash = Math.imul(hash, 16777619)
      else hash = ((hash << 1) + (hash << 4) + (hash << 7) + (hash << 8) + (hash << 24)) >>> 0
    }
    return (hash >>> 0).toString(36)
  }

  function messageSignatureFor(items) {
    var signature = String(items.length) + "|" + root.pendingUser.length + ":" + logic.hashText(root.pendingUser)
    for (var i = 0; i < items.length; i++) {
      var message = items[i]
      var time = message.time || {}
      var active = i === items.length - 1
      signature += "|" + (message.id || "") + ":" + (message.type || "") + ":"
        + (message.text ? message.text.length : 0) + ":" + (message.finish || "") + ":" + (message.error ? 1 : 0)
        + ":" + logic.messageImages(message).length
        + ":" + (time.streamed || 0) + ":" + (time.completed || 0)
      if (active && typeof message.text === "string") signature += ":" + logic.hashText(message.text)
      if (message.type === "assistant") {
        signature += ":" + (message.model?.providerID || "") + "/" + (message.model?.id || message.model?.modelID || "")
        var parts = message.content || []
        for (var j = 0; j < parts.length; j++) {
          var part = parts[j]
          var state = part.state || {}
          signature += ":" + (part.type || "") + ":" + (part.text ? part.text.length : 0)
            + ":" + (state.status || "") + ":" + (state.error ? 1 : 0)
          if (active) {
            if (typeof part.text === "string") signature += ":" + logic.hashText(part.text)
            if (part.type === "tool") {
              signature += ":" + logic.hashText(JSON.stringify(state.input || null))
                + ":" + logic.hashText(JSON.stringify(state.content || null))
            }
          }
        }
      }
    }
    return signature
  }

  function syncMessages(data) {
    var items = data && data.data ? data.data : []
    var signature = logic.messageSignatureFor(items)
    if (signature === root.messageSignature && root.messageModel.count > 0) return
    root.messageSignature = signature

    var entries = []
    var pendingFound = false
    var latestActivity = ""

    for (var i = 0; i < items.length && entries.length < 300; i++) {
      var message = items[i]
      if (message.type === "user" && typeof message.text === "string") {
        if (message.id) root.lastUserMessageId = message.id
        if (message.text === root.pendingUser) pendingFound = true
        entries.push({ who: root.i18n.t("you"), body: logic.clip(message.text), kind: "user", images: logic.messageImages(message) })
      } else if (message.type === "assistant") {
        var parts = message.content || []
        var assistantImages = logic.messageImages(message)
        var chunks = []
        for (var j = 0; j < parts.length; j++) {
          if (parts[j].type === "text" && typeof parts[j].text === "string") {
            chunks.push(parts[j].text)
          } else if (parts[j].type === "tool") {
            var state = parts[j].state || {}
            var summary = logic.toolSummary(parts[j].name, state.input)
            var output = logic.toolContent(state)
            entries.push({
              who: "Tool",
              body: logic.clipTool(summary + (state.status ? " · " + state.status : "") + (output !== "" ? "\n" + output : "")),
              kind: "tool",
              images: []
            })
            if (state.status === "running" || state.status === "streaming") latestActivity = "Running " + summary
          } else if (parts[j].type === "reasoning" && typeof parts[j].text === "string" && parts[j].text.trim() !== "") {
            entries.push({ who: "Thinking", body: logic.clipTool(parts[j].text), kind: "thinking", images: [] })
          }
        }
        var text = chunks.join("\n\n")
        var messageModel = ModelNames.displayFor(message.model, root.providerNames)
        var speaker = root.i18n.t("agent") + (messageModel ? " · " + messageModel : "")
        if (text !== "") {
          entries.push({
            who: speaker,
            body: logic.clip(text),
            kind: "assistant",
            images: assistantImages
          })
        } else if (assistantImages.length > 0) {
          entries.push({
            who: speaker,
            body: "",
            kind: "assistant",
            images: assistantImages
          })
        }
        if (message.error) root.errorText = root.api.errorMessage(message.error, 0)
      }
    }

    if (pendingFound) root.pendingUser = ""
    else if (root.pendingUser !== "") entries.push({ who: root.i18n.t("you"), body: logic.clip(root.pendingUser), kind: "user", images: root.pendingImages })
    if (pendingFound) root.pendingImages = []

    root.activityText = latestActivity
    var common = Math.min(root.messageModel.count, entries.length)
    for (var m = 0; m < common; m++) {
      var entry = entries[m]
      var current = root.messageModel.get(m)
      if (!logic.sameImages(current.images, entry.images || [])) {
        root.messageModel.set(m, entry)
        continue
      }
      if (current.who !== entry.who) root.messageModel.setProperty(m, "who", entry.who)
      if (current.body !== entry.body) root.messageModel.setProperty(m, "body", entry.body)
      if (current.kind !== entry.kind) root.messageModel.setProperty(m, "kind", entry.kind)
    }
    for (var n = common; n < entries.length; n++) root.messageModel.append(entries[n])
    while (root.messageModel.count > entries.length) root.messageModel.remove(root.messageModel.count - 1)
  }

  function transcript() {
    var lines = []
    for (var i = 0; i < root.messageModel.count; i++) {
      var message = root.messageModel.get(i)
      lines.push(message.who + ": " + message.body)
    }
    var text = lines.join("\n\n")
    return text.length > 20000 ? text.substring(text.length - 20000) : text
  }

  function appendInfo(who, text) {
    root.messageModel.append({ who: who, body: logic.clip(text), kind: "tool", images: [] })
    logic.trimMessages()
  }
}
