.pragma library

// Presentation-only helpers for the daemon-owned run view.
//
// Planning, scheduling, retries, verification, synthesis, and persistence are
// owned by yylva-d. This module deliberately contains no state machine, no
// prompt construction, and no session dispatch logic.

function statusCounts(run) {
  var counts = { pending: 0, running: 0, verifying: 0, done: 0, failed: 0, cancelled: 0 }
  var tasks = run && run.tasks instanceof Array ? run.tasks : []
  for (var i = 0; i < tasks.length; i++) {
    var status = String(tasks[i].status || "pending")
    if (counts[status] === undefined) counts[status] = 0
    counts[status] += 1
  }
  return counts
}

// The daemon runs locally. Only expose routes from the local run catalog and
// keep roles hidden by the chosen mode out of the submitted form.
function profileDefault(client, choices) {
  // Codex uses the launch profile's model and has no model catalog.
  return client?.capabilities?.backend === "codex" && !choices.length
}

function visibleRoles(mode, roles, profile) {
  if (profile) return { orchestrator: "", executor: "", verifier: "", workers: [] }
  return {
    orchestrator: roles.orchestrator || "",
    executor: mode === "plan" ? "" : roles.executor || "",
    verifier: mode === "plan" ? "" : roles.verifier || "",
    workers: mode === "team" && Array.isArray(roles.workers) ? roles.workers : []
  }
}

function roleProblem(device, mode, roles, choices, profile) {
  if (device !== "local") return "Select This device for local orchestration."
  if (profile) return ""
  if (!choices.length) return "No orchestration models available on this device."
  function available(key) { return choices.some(row => row.value === key) }
  if (!available(roles.orchestrator)) return "Choose an available orchestrator model."
  if (mode === "plan") return ""
  if (!available(roles.executor)) return "Choose an available executor model."
  if (!available(roles.verifier)) return "Choose an available verifier model."
  if (mode === "team" && (roles.workers || []).some(key => !available(key)))
    return "Deselect unavailable workers or choose other models."
  return ""
}
