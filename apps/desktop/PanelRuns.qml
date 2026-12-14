import QtQuick
import "Orchestrator.js" as RunForm

// Orchestration form, selected run and revision-bound daemon actions.
QtObject {
  id: logic
  required property var root
  property bool creating: false
  property int createSerial: 0

  function ensureOrchestratorRoles() {
    var roles = {
      orchestrator: root.orchestratorRoles.orchestrator || "",
      executor: root.orchestratorRoles.executor || "",
      verifier: root.orchestratorRoles.verifier || "",
      workers: root.orchestratorRoles.workers instanceof Array ? root.orchestratorRoles.workers.slice() : []
    }
    // Never replace a saved route with a provider from another account.
    var fallback = root.orchestratorModelChoices.find(row => row.value === root.currentModelKey)?.value || ""
    if (!roles.orchestrator) roles.orchestrator = fallback
    if (!roles.executor) roles.executor = fallback
    if (!roles.verifier) roles.verifier = fallback
    if (!roles.workers.length && fallback) roles.workers = [fallback]
    root.orchestratorRoles = roles
  }

  function setOrchestratorRole(role, value) {
    var roles = {
      orchestrator: root.orchestratorRoles.orchestrator,
      executor: root.orchestratorRoles.executor,
      verifier: root.orchestratorRoles.verifier,
      workers: root.orchestratorRoles.workers.slice()
    }
    roles[role] = value
    root.orchestratorRoles = roles
    root.saveState()
  }

  function setOrchestratorWorkers(values) {
    var roles = {
      orchestrator: root.orchestratorRoles.orchestrator,
      executor: root.orchestratorRoles.executor,
      verifier: root.orchestratorRoles.verifier,
      workers: values instanceof Array ? values : []
    }
    root.orchestratorRoles = roles
    root.saveState()
  }

  function useCurrentModelForRoles() {
    var key = root.currentModelKey
    if (!root.orchestratorModelChoices.some(row => row.value === key)) return
    root.orchestratorRoles = { orchestrator: key, executor: key, verifier: key, workers: [key] }
    root.saveState()
  }

  function openOrchestrator(mode, goal) {
    if (!root.opened) root.open()
    logic.ensureOrchestratorRoles()
    if (mode) root.orchestratorMode = mode
    if (goal !== undefined) root.orchestratorGoal = goal
    root.paletteOpen = false
    root.gitOpen = false
    root.changelogOpen = false
    root.orchestratorOpen = true
  }

  function clearSelected() {
    // Drop callbacks and prompts attached to the previous selection. A
    // device change also invalidates callbacks in the shared Api.js binding.
    root.runPollSerial++
    root.runPollBusy = false
    root.runPollTicks = 0
    root.lastRunPoll = ""
    for (var sessionId in root.runSessions)
      if (sessionId !== root.sessionId) root.sessions.clearActionsForSession(sessionId)
    root.activeRun = null
    root.runSessions = {}
  }

  function disconnected() {
    logic.createSerial++
    logic.creating = false
    logic.clearSelected()
  }

  function resetOrchestrator() {
    // Reset only the local form and action target. The explicit cancel
    // command is the only way this controller asks to stop a daemon run.
    logic.clearSelected()
    root.managerRunId = ""
    root.managerReviewId = ""
    root.orchestratorGoal = ""
    if (root.managerView === "run" || root.managerView === "review") root.showInbox()
  }

  function isDaemonRun() {
    return !!root.activeRun && root.activeRun.daemon === true && root.activeRun.id === root.managerRunId
  }

  function mapDaemonRun(data) {
    if (!data) return null
    var run = JSON.parse(JSON.stringify(data))
    run.daemon = true
    run.maxAttempts = Number(run.max_attempts || 2)
    run.approved = run.approved_revision !== null && run.approved_revision !== undefined
    run.planText = run.plan && run.plan.notes ? run.plan.notes : (run.result || "")
    run.watch = []
    run.cost = Number(run.cost || 0)
    run.tokens = Number(run.tokens || 0)
    run.sessionCosts = {}
    run.sessionTokens = {}
    run.tasks = Array.isArray(run.tasks) ? run.tasks : []
    for (var i = 0; i < run.tasks.length; i++) {
      var task = run.tasks[i]
      task.verifyAttempts = Number(task.verify_attempts || 0)
      task.sessionId = task.session_id || ""
      task.worktreeId = task.worktree_id || ""
    }
    return run
  }

  function syncDaemonRun(data) {
    // A list preview or a late response must not change the active IPC target.
    if (!data || !root.managerRunId || root.managerRunId !== data.id
        || !Number.isSafeInteger(data.revision) || !Number.isSafeInteger(data.generation)
        || !Array.isArray(data.tasks)) return false
    var previous = root.activeRun
    if (previous && previous.id === data.id
        && (previous.revision > data.revision || previous.generation > data.generation)) return false
    var mapped = logic.mapDaemonRun(data)
    root.activeRun = mapped
    var sessions = Object.create(null)
    var list = mapped.sessions instanceof Array ? mapped.sessions : []
    for (var i = 0; i < list.length; i++) {
      var entry = list[i]
      if (!entry || !entry.session_id || (entry.device_id || "local") !== root.currentDeviceId
          || entry.generation !== mapped.generation) continue
      sessions[entry.session_id] = {
        runId: mapped.id,
        role: entry.purpose || "",
        taskId: entry.task_id || ""
      }
    }
    // A generation change may replace the whole set of workers. Do not
    // leave questions or permission prompts targeting retired sessions.
    var replaced = previous && previous.generation !== mapped.generation
    for (var sessionId in root.runSessions)
      if (sessionId !== root.sessionId && (replaced || !sessions[sessionId]))
        root.sessions.clearActionsForSession(sessionId)
    root.runSessions = sessions
    root.lastRunPoll = new Date().toISOString()
    return true
  }

  function pollRun() {
    if (!logic.isDaemonRun() || root.runPollBusy) return
    var runId = root.activeRun.id
    var serial = root.runPollSerial
    root.runPollTicks++
    root.runPollBusy = true
    root.client.getRun(runId, function(ok, status, data, error) {
      if (serial !== root.runPollSerial) return
      root.runPollBusy = false
      if (ok && data && data.id === runId) logic.syncDaemonRun(data)
    })
  }

  function startDaemonRun(spec) {
    if (logic.creating) return
    logic.ensureOrchestratorRoles()
    var goal = String(spec.goal || "").trim()
    var mode = spec.mode || root.orchestratorMode
    if (!goal) {
      root.errorText = "Enter a goal before starting a run"
      return
    }
    var profile = RunForm.profileDefault(root.client, root.orchestratorModelChoices)
    var roles = RunForm.visibleRoles(mode, spec.roles || root.orchestratorRoles, profile)
    var problem = RunForm.roleProblem(root.currentDeviceId, mode, roles, root.orchestratorModelChoices, profile)
    if (problem) {
      root.errorText = problem
      return
    }
    var serial = ++logic.createSerial
    var selection = root.runPollSerial
    var previousId = root.managerRunId
    var wasOpen = root.orchestratorOpen
    logic.creating = true
    root.errorText = ""
    root.client.createRun({
      goal: goal,
      mode: mode,
      workspace: root.workspaceDirectory,
      roles: roles,
      budget: Number(spec.budget || 0),
      concurrency: Number(spec.concurrency || root.orchestratorConcurrency || 2),
      maxAttempts: mode === "boost" ? 4 : 2
    }, function(ok, status, data, error) {
      if (serial !== logic.createSerial) return
      logic.creating = false
      if (!ok || !data || !root.api.validSessionId(data.id)) {
        root.errorText = error || "Could not create run"
        return
      }
      if (selection === root.runPollSerial && previousId === root.managerRunId
          && (!wasOpen || root.orchestratorOpen)) {
        root.showRun(data.id)
        logic.syncDaemonRun(data)
      }
      root.client.startRunPlan(data.id, logic.responseFor(data.id, "start planning"))
    })
  }

  function responseFor(runId, action) {
    var serial = root.runPollSerial
    return function(ok, status, data, error) {
      if (serial !== root.runPollSerial || root.managerRunId !== runId) return
      if (!ok || !data || data.id !== runId) {
        root.errorText = error || "Could not " + action
        return
      }
      logic.syncDaemonRun(data)
    }
  }

  function approveDaemonRun() {
    if (!logic.isDaemonRun()) return
    var run = root.activeRun
    if (!run.plan || !run.plan.graph_hash) {
      root.errorText = "The plan has no task graph to approve"
      return
    }
    root.client.approveRun(run.id, run.revision, run.plan.graph_hash, run.generation,
                           logic.responseFor(run.id, "approve run"))
  }

  function daemonRunAction(action) {
    if (!logic.isDaemonRun()) return
    var runId = root.activeRun.id
    root.client.runAction(runId, action, {}, logic.responseFor(runId, action + " run"))
  }

  function startOrchestratedRun(spec) {
    if (root.daemonRunsAvailable) {
      logic.startDaemonRun(spec)
      return
    }
    root.errorText = "A yylva daemon with run support is required"
  }
  function approveOrchestratorPlan() {
    logic.approveDaemonRun()
  }
  function pauseOrchestrator() {
    logic.daemonRunAction("pause")
  }
  function resumeOrchestrator() {
    logic.daemonRunAction("resume")
  }
  function cancelOrchestrator() {
    logic.daemonRunAction("cancel")
  }
  function retryOrchestratorTask(taskId) {
    if (!logic.isDaemonRun()) return
    var runId = root.activeRun.id
    root.client.retryTask(runId, taskId, logic.responseFor(runId, "retry task"))
  }
  function exportOrchestratorRun() {
    var run = root.activeRun
    if (!logic.isDaemonRun() || !root.api.validSessionId(run.id)) return
    var lines = [
      "# " + (run.title || run.goal || "yylva_ run"),
      "",
      "Goal: " + run.goal,
      "Mode: " + run.mode,
      "Status: " + run.status,
      "",
      "## Plan",
      "",
      run.planText || "(none)",
      "",
      "## Tasks",
      ""
    ]
    for (var i = 0; i < run.tasks.length; i++) {
      var task = run.tasks[i]
      lines.push("### " + task.title + " [" + task.status + "]")
      lines.push("")
      lines.push(task.description)
      if (task.result) lines.push("\nResult:\n" + task.result)
      if (task.verdict) lines.push("\nVerdict:\n" + task.verdict)
      lines.push("")
    }
    if (run.result) lines.push("## Walkthrough\n\n" + run.result)
    var path = root.stateDir + "/run-" + run.id + ".md"
    root.composer.exportFile.path = path
    root.composer.exportFile.setText(lines.join("\n"))
    root.statusText = "Exported run to " + path
  }

  // Run detail refreshes its own snapshot and sends it to syncDaemonRun.
  // Keep the IPC target fresh when that surface is no longer visible.
  readonly property Timer runPollTimer: Timer {
    interval: 2000
    repeat: true
    running: root.daemonRunsAvailable && logic.isDaemonRun()
      && !(root.managerView === "run" && (root.standaloneMode || root.opened))
      && ["done", "cancelled", "failed"].indexOf(root.activeRun.status) < 0
    onTriggered: logic.pollRun()
  }
}
