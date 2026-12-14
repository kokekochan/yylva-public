import QtQuick
import Quickshell
import Quickshell.Io
import qs.Commons as Commons
import "IconResolver.js" as IconResolver
import "ThemeTokens.js" as ThemeTokens

// Theme, color commands and the read-only map from the Rust icon generator.
QtObject {
  id: logic
  required property var root

  // Use the live shell palette even when no colors.toml exists.
  readonly property var systemPalette: Object.assign({
    accent: Commons.Color.accent, background: Commons.Color.background,
    foreground: Commons.Color.foreground, warning: Commons.Color.warning,
    urgent: Commons.Color.urgent
  }, root.themePalette)
  property string painted: ""

  function parseColorSpec(text) {
    var t = String(text || "").trim().toLowerCase()
    if (t === "") return null
    if (root.themePalette[t]) return Qt.color(root.themePalette[t])
    var m = /^rgba?\(\s*([\d.]+)\s*,\s*([\d.]+)\s*,\s*([\d.]+)\s*(?:,\s*([\d.]+%?)\s*)?\)$/.exec(t)
    if (m) {
      var a = m[4] === undefined ? 1 : (m[4].slice(-1) === "%" ? parseFloat(m[4]) / 100 : parseFloat(m[4]))
      return Qt.rgba(Math.min(255, +m[1]) / 255, Math.min(255, +m[2]) / 255, Math.min(255, +m[3]) / 255, Math.max(0, Math.min(1, a)))
    }
    m = /^#?([0-9a-f]{3}|[0-9a-f]{6}|[0-9a-f]{8})$/.exec(t)
    if (m) {
      var h = m[1]
      if (h.length === 3) h = h[0] + h[0] + h[1] + h[1] + h[2] + h[2]
      var alpha = h.length === 8 ? parseInt(h.substr(6, 2), 16) / 255 : 1   // CSS order #RRGGBBAA
      return Qt.rgba(parseInt(h.substr(0, 2), 16) / 255, parseInt(h.substr(2, 2), 16) / 255, parseInt(h.substr(4, 2), 16) / 255, alpha)
    }
    return null
  }

  function computeBrand(key, shade, alpha, custom, palette, saturation) {
    // Old saved shade/saturation values must not silently tint the default.
    if (root.themeMode !== "custom")
      return Qt.alpha(Qt.color(ThemeTokens.tokens(root.themeMode, logic.systemPalette).accent), alpha)
    var base = custom !== "" ? logic.parseColorSpec(custom) : null
    if (!base) base = palette && palette[key] ? Qt.color(palette[key]) : Commons.Color.accent
    var sat = Math.max(0, Math.min(1, base.hslSaturation * (saturation > 0 ? saturation : 1)))
    var light = Math.max(0.05, Math.min(0.95, base.hslLightness / (shade > 0 ? shade : 1)))
    var a = Math.max(0.05, Math.min(1, alpha * (custom !== "" ? base.a : 1)))
    return Qt.hsla(Math.max(0, base.hslHue), sat, light, a)
  }

  function loadThemePalette() {
    var out = {}
    var lines = String(logic.themeColorsFile.text() || "").split("\n")
    for (var i = 0; i < lines.length; i++) {
      var m = /^\s*([a-z_0-9]+)\s*=\s*"(#[0-9a-fA-F]{6,8})"/.exec(lines[i])
      if (m) out[m[1]] = m[2]
    }
    root.themePalette = out
  }

  function setAccent(spec) {
    var t = String(spec || "").trim()
    if (t === "") { root.statusText = "Give a theme colour (color2), #hex or rgba()"; return }
    var low = t.toLowerCase()
    if (low === "theme" || low === "follow") { root.accentKey = "accent"; root.accentCustom = ""; root.accentShade = 1 }
    else if (root.themePalette[low]) { root.accentKey = low; root.accentCustom = "" }
    else if (logic.parseColorSpec(t)) { root.accentCustom = t }
    else { root.errorText = "Not a colour: " + t; return }
    root.themeMode = "custom"
    root.statusText = "Accent: " + t
    root.saveState()
  }

  function setAccentShade(value) {
    var v = parseFloat(value)
    if (!(v > 0)) return
    root.themeMode = "custom"
    root.accentShade = Math.max(0.5, Math.min(2.5, v))
    root.saveState()
  }

  function percentArg(value, fallback) {
    var v = parseFloat(String(value || "").replace("%", ""))
    if (isNaN(v)) return fallback
    return v > 1 ? v / 100 : v
  }

  function setAccentAlpha(value) {
    root.accentAlpha = Math.max(0.1, Math.min(1, logic.percentArg(value, 1)))
    root.statusText = "Accent opacity " + Math.round(root.accentAlpha * 100) + "%"
    root.saveState()
  }

  function setPanelOpacity(value) {
    root.panelOpacity = Math.max(0.4, Math.min(1, logic.percentArg(value, 1)))
    root.statusText = "Background opacity " + Math.round(root.panelOpacity * 100) + "%"
    root.saveState()
  }

  function setAccentSaturation(value) {
    var v = parseFloat(value)
    if (!(v >= 0)) return
    root.themeMode = "custom"
    root.accentSaturation = Math.max(0, Math.min(4, v))
    root.saveState()
  }

  function applyPreset(key, shade, saturation, label) {
    root.themeMode = "custom"
    root.accentCustom = ""; root.accentKey = key; root.accentShade = shade; root.accentSaturation = saturation
    root.statusText = "yylva_ theme: " + label
    root.saveState()
  }

  function setThemeMode(mode) {
    var value = String(mode || "").toLowerCase()
    if (value !== "yylva-green" && value !== "system") {
      root.errorText = "Theme must be yylva-green or system"
      return
    }
    root.themeMode = value
    root.accentAlpha = 1
    root.accentCustom = ""
    root.accentShade = 1
    root.accentSaturation = 1
    root.statusText = "yylva_ theme: " + ThemeTokens.tokens(value, root.themePalette).name
    root.saveState()
  }

  function resetAccent() {
    root.accentAlpha = 1; root.panelOpacity = 1
    root.accentKey = "color2"
    logic.setThemeMode("yylva-green")
  }

  function brandHex() {
    function part(value) {
      var text = Math.max(0, Math.min(255, Math.round(value * 255))).toString(16)
      return text.length < 2 ? "0" + text : text
    }
    return (part(root.brandColor.r) + part(root.brandColor.g) + part(root.brandColor.b)).toUpperCase()
  }

  // The Rust icon pipeline owns generation. Reload its resulting map.
  function applyBrand() {
    var hex = logic.themeColorHex()
    if (root.eventLeader && painted !== hex) {
      var cli = root.moduleName === "yylva-dev" || Quickshell.env("YYLVA_PROFILE") === "development" ? "yylva-dev" : "yylva"
      Quickshell.execDetached([cli, "icons", "--theme-accent", hex])
      painted = hex
    }
    logic.refreshIcons()
  }

  function applyThemePrefs(data) {
    if (!data) return
    if (typeof data.themeMode === "string") root.themeMode = data.themeMode
    if (typeof data.accentKey === "string") root.accentKey = data.accentKey
    if (typeof data.accentShade === "number") root.accentShade = data.accentShade
    if (typeof data.accentSaturation === "number") root.accentSaturation = data.accentSaturation
    if (typeof data.accentAlpha === "number") root.accentAlpha = data.accentAlpha
    if (typeof data.accentCustom === "string") root.accentCustom = data.accentCustom
    if (typeof data.panelOpacity === "number") root.panelOpacity = data.panelOpacity
  }

  function themeColorHex() {
    var color = root.brandColor
    if (!color) return "5EEA8C"
    function part(value) {
      var text = Math.max(0, Math.min(255, Math.round(value * 255))).toString(16)
      return text.length < 2 ? "0" + text : text
    }
    return (part(color.r) + part(color.g) + part(color.b)).toUpperCase()
  }

  function refreshIcons() {
    if (!root.serviceReady || root.rawModels.length === 0) return
    if (!root.eventLeader) {
      logic.iconMapFile.reload()
      return
    }
    var vendors = {}
    for (var i = 0; i < root.rawModels.length; i++) {
      var model = root.rawModels[i]
      if (!model || typeof model.providerID !== "string") continue
      vendors[IconResolver.vendorFor(model.providerID, model.id || model.modelID)] = true
    }
    var providerIds = Object.keys(root.providerNames)
    for (var p = 0; p < providerIds.length; p++)
      vendors[IconResolver.vendorFor(providerIds[p], "")] = true
    var list = Object.keys(vendors).sort()
    var color = logic.themeColorHex()
    var signature = list.join(",") + "|" + color
    if (signature === root.iconSignature && Object.keys(root.iconMap).length > 0) return
    root.iconSignature = signature
    // Only the Rust icon generator writes this map.
    logic.iconMapFile.reload()
  }

  function loadIconMap() {
    var data = null
    try {
      data = JSON.parse(logic.iconMapFile.text())
    } catch (e) {
      data = null
    }
    if (!data || typeof data !== "object") return
    root.iconMap = data
    root.iconRevision += 1
  }

  function modelIcon(model) {
    var revision = root.iconRevision
    if (!model) return IconResolver.iconForModel(model)
    var vendor = IconResolver.vendorFor(model.providerID, model.modelID || model.id)
    var cached = root.iconMap[vendor]
    if (cached) return cached.indexOf("://") >= 0 ? cached : "file://" + cached
    return IconResolver.iconForModel(model)
  }

  function providerIcon(providerID) {
    var revision = root.iconRevision
    var vendor = IconResolver.vendorFor(providerID, "")
    var cached = root.iconMap[vendor]
    if (cached) return cached.indexOf("://") >= 0 ? cached : "file://" + cached
    return IconResolver.iconForProvider(providerID)
  }

  readonly property FileView themeColorsFile: FileView {
    path: root.paths.stateHome + "/omarchy/current/theme/colors.toml"
    watchChanges: true
    printErrors: false
    onLoaded: logic.loadThemePalette()
    onFileChanged: reload()
  }

  readonly property Timer brandApplyTimer: Timer {
    interval: 400
    onTriggered: logic.applyBrand()
  }

  readonly property FileView iconMapFile: FileView {
    path: root.stateDir + "/icon-map.json"
    atomicWrites: true
    watchChanges: true
    printErrors: false
    onLoaded: logic.loadIconMap()
    onFileChanged: reload()
  }
}
