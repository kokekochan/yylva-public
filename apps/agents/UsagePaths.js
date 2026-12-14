.pragma library

// StandardPaths returns local file URLs. Quickshell FileView and subprocess
// arguments both take filesystem paths, including spaces in directory names.
function localPath(url) {
  return decodeURIComponent(String(url).replace(/^file:\/\//, ""))
}

// Legacy configuration permits relative folders and home shorthand. Expand
// the user's setting without a shell or any installation-specific default.
function expand(path, home) {
  var value = String(path || "").trim()
  if (value === "" || value.charAt(0) === "/") return value
  var parts = value.split("/")
  if (parts[0] === "~" || parts[0] === "$HOME") parts.shift()
  return parts.length ? home + "/" + parts.join("/") : home
}
