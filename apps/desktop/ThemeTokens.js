.pragma library
.import QtQuick 2.15 as Quick

// One square-edged Qt surface. All geometry is in logical pixels; Qt applies
// display scaling. The shell's own accent can be opted into with System.
var type = { small: 11, label: 12, body: 13, subtitle: 15, title: 18 }
var space = { hair: 1, xs: 4, sm: 8, md: 12, lg: 16, xl: 24, xxl: 32 }
var radius = { control: 0, panel: 0, popup: 0 }
var elevation = { content: 0, header: 1, overlay: 10, dialog: 20, rim: 100 }
var motion = { hover: 80, transition: 120, easing: Quick.Easing.OutCubic }
var density = {
  compact: { control: 26, row: 32, padding: 8 },
  normal: { control: 32, row: 40, padding: 12 }
}
var yylvaGreen = {
  name: "Yylva Green",
  fontFamily: "monospace",
  accent: "#5eea8c",
  accentStrong: "#2f9e62",
  success: "#5eea8c",
  warning: "#bdedc8",
  danger: "#dcffe4",
  foreground: "#edf2ef",
  muted: "#a1b0a9",
  background: "#111314",
  surface: "#191b1c",
  panel: "#202423",
  border: "#38423e",
  selection: "#193728",
  hover: "#213129",
  onAccent: "#0a160e",
  scrim: "#be070a09",
  type: type, space: space, radius: radius, elevation: elevation,
  motion: motion, density: density
}

function ink(color) {
  if (Qt.colorEqual(color, yylvaGreen.accent)) return yylvaGreen.onAccent
  var c = Qt.color(color)
  function linear(x) {
    return x <= 0.04045 ? x / 12.92 : Math.pow((x + 0.055) / 1.055, 2.4)
  }
  var light = 0.2126 * linear(c.r) + 0.7152 * linear(c.g) + 0.0722 * linear(c.b)
  return light > 0.179 ? "#000000" : "#ffffff"
}

function tokens(mode, palette, custom) {
  if (mode !== "system" && (mode !== "custom" || !custom)) return yylvaGreen
  var p = mode === "system" ? palette || {} : { accent: custom }
  var t = Object.assign({}, yylvaGreen)
  t.name = mode === "system" ? "System" : "Custom"
  t.foreground = p.foreground || "#ededed"
  t.background = p.background || "#111111"
  t.accent = p.accent || p.color2 || t.foreground
  t.accentStrong = t.accent
  t.success = t.accent
  t.warning = p.warning || p.color3 || t.foreground
  t.danger = p.urgent || p.color1 || t.foreground
  t.onAccent = ink(t.accent)
  t.scrim = Qt.alpha(t.background, 0.76)
  t.surface = Qt.tint(t.background, Qt.alpha(t.foreground, 0.045))
  t.panel = Qt.tint(t.background, Qt.alpha(t.foreground, 0.08))
  t.border = Qt.tint(t.background, Qt.alpha(t.foreground, 0.23))
  t.muted = Qt.tint(t.background, Qt.alpha(t.foreground, 0.72))
  t.selection = Qt.tint(t.background, Qt.alpha(t.accent, 0.18))
  t.hover = Qt.tint(t.background, Qt.alpha(t.accent, 0.09))
  return t
}
