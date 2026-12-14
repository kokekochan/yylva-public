.pragma library

function parse(text) {
  var data
  try {
    data = JSON.parse(String(text || "[]"))
  } catch (e) {
    return []
  }
  if (!Array.isArray(data)) return []
  var entries = []
  for (var i = 0; i < data.length; i++) {
    var item = data[i]
    if (!item || typeof item !== "object") continue
    var changes = item.changes
    if (typeof changes === "string") changes = [changes]
    if (!Array.isArray(changes)) changes = []
    var cleanChanges = []
    for (var j = 0; j < changes.length; j++) {
      if (typeof changes[j] === "string" && changes[j].trim() !== "") cleanChanges.push(changes[j].trim())
    }
    var files = Array.isArray(item.files) ? item.files : []
    var cleanFiles = []
    for (var k = 0; k < files.length; k++) {
      if (typeof files[k] === "string" && files[k].trim() !== "") cleanFiles.push(files[k].trim())
    }
    entries.push({
      id: String(item.id || item.date || i),
      date: String(item.date || ""),
      title: String(item.title || "What changed"),
      changes: cleanChanges,
      files: cleanFiles
    })
  }
  return entries
}

function serialize(entries) {
  return JSON.stringify(entries, null, 2) + "\n"
}

function add(entries, title, changes, files) {
  var list = Array.isArray(entries) ? entries.slice() : []
  if (typeof changes === "string") changes = [changes]
  changes = Array.isArray(changes) ? changes : []
  var now = new Date()
  var cleanChanges = []
  for (var i = 0; i < changes.length; i++) {
    if (typeof changes[i] === "string" && changes[i].trim() !== "") cleanChanges.push(changes[i].trim())
  }
  list.unshift({
    id: String(now.getTime()),
    date: now.toISOString().slice(0, 10),
    title: String(title || "What changed"),
    changes: cleanChanges,
    files: Array.isArray(files) ? files : []
  })
  return list
}