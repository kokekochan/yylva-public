.pragma library

// Project a daemon snapshot into the three list sections. No scheduler or
// permission logic belongs here. Always keep the attention ID for actions.
function validId(id) {
  return typeof id === "string" && !!id.trim() && id !== "." && id !== ".."
      && !/[\u0000-\u001f\u007f-\u009f\u2028-\u202e\u2066-\u2069]/.test(id)
}

function project(path) {
  return String(path || "").split("/").filter(Boolean).pop() || "Local"
}

function label(value) {
  const clean = String(value || "").replace(/[_\-.]+/g, " ").trim()
  return clean.charAt(0).toUpperCase() + clean.substring(1)
}

function ago(when, now) {
  if (!when) return ""
  const m = Math.floor((now - when) / 60000)
  if (m < 1) return "now"
  if (m < 60) return m + "m"
  if (m < 1440) return Math.floor(m / 60) + "h"
  return Math.floor(m / 1440) + "d"
}

function clock(when) {
  return when ? Qt.formatTime(new Date(when), "HH:mm") : ""
}

function card(run, item, group) {
  return {
    key: item ? "attention:" + item.id : "run:" + run.id,
    id: run ? run.id : item.run_id || "",
    title: (run && run.goal) || item?.title || run?.id || "",
    reason: item?.title || label(run?.status),
    time: item?.created_at || run?.updated_at || 0,
    group: group, run: run || null, item: item || null
  }
}

function sections(snapshot, attention, showRuns) {
  const cards = Object.create(null)
  const mentioned = Object.create(null)
  const seen = Object.create(null)
  const rows = [], later = []
  if (!snapshot || !Array.isArray(snapshot.active) || !Array.isArray(snapshot.completed)
      || !Array.isArray(attention)) return null
  for (const run of snapshot.active.concat(snapshot.completed)) {
    if (!run || !validId(run.id) || cards[run.id]) return null
    cards[run.id] = run
  }
  for (const item of attention) {
    if (!item || !validId(item.id) || seen[item.id] || (item.run_id && !validId(item.run_id))) return null
    seen[item.id] = true
    if (showRuns || item.status === "resolved") continue
    if (item.status === "open") {
      rows.push(card(cards[item.run_id], item, "Needs me"))
      if (item.run_id) mentioned[item.run_id] = true
    } else {
      later.push(card(cards[item.run_id], item, item.status === "snoozed" ? "Snoozed" : "Seen"))
    }
  }
  for (const run of snapshot.active) {
    if (!mentioned[run.id]) rows.push(card(run, null, "Working"))
  }
  for (const run of snapshot.completed) {
    if (!mentioned[run.id]) rows.push(card(run, null, "Done"))
  }
  return rows.concat(later.sort((a, b) => a.group.localeCompare(b.group)))
}

function filter(rows, query, workspace) {
  const q = query.trim().toLowerCase()
  if (!q && !workspace) return rows
  return rows.filter(r => (!workspace || r.run?.workspace === workspace) &&
    (!q || [r.title, r.id, r.reason, r.group, r.run?.workspace, r.item?.body]
      .join(" ").toLowerCase().indexOf(q) !== -1))
}

function planText(run) {
  if (!run) return ""
  const p = run.plan
  if (!p) return run.result || run.error || "No plan available."
  let lines = [p.goal || run.goal, p.notes || "", "Workspace  " + run.workspace,
    "Mode  " + run.mode + "    Parallel  " + run.concurrency + "    Budget  " + run.budget,
    "Revision  " + run.revision + "    Generation  " + run.generation,
    "Graph  " + p.graph_hash]
  for (const test of p.acceptance || []) lines.push("[ ] " + test)
  for (const task of p.tasks || []) {
    lines.push("", task.id + "  " + task.title, task.description || "")
    if (task.role) lines.push("Role  " + task.role)
    if (task.depends?.length) lines.push("After  " + task.depends.join(", "))
    if (task.files?.length) lines.push("Files  " + task.files.join(", "))
    for (const test of task.acceptance || []) lines.push("[ ] " + test)
  }
  return lines.join("\n")
}
