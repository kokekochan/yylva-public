import QtQuick
import qs.Ui
import qs.Commons

// Tray commands share the same controller and validation paths as the app.
ShellIpc {
  required property var root
  target: root.ipcTarget
  function open(): void { root.open() }
  function close(): void { root.close() }
  function show(): void { root.open() }
  function hide(): void { root.close() }
  function toggle(): void { root.toggle() }
  function agents(): string { root.toggleAgents(); return "ok" }
  function send(text: string): string { root.sendText(text, false); return "ok" }
  function reset(): string { root.resetChat(); return "ok" }
  function stop(): string { root.stopCurrent(); return "ok" }
  function transcript(): string { return root.transcript() }
  function models(): string { return root.models() }
  function icons(): string { return JSON.stringify(root.iconMap) }
  function changelog(): string { return JSON.stringify(root.changelogEntries) }
  function showChangelog(): string { root.showChangelogPanel(); return "ok" }
  function addChangelog(json: string): string {
    var data = null
    try {
      data = JSON.parse(json)
    } catch (e) {
      return "invalid-json"
    }
    if (!data || typeof data.title !== "string" || data.title.trim() === "") return "missing-title"
    var changes = data.changes
    if (typeof changes === "string") changes = [changes]
    if (!Array.isArray(changes) || changes.length === 0) return "missing-changes"
    var files = Array.isArray(data.files) ? data.files : []
    root.addChangelogEntry(data.title.trim().substring(0, 120), changes.slice(0, 10), files.slice(0, 20))
    return "ok"
  }
  function sessions(): string {
    var out = []
    for (var i = 0; i < root.chatSessions.length; i++)
      out.push({ id: root.chatSessions[i].id, title: root.chatSessions[i].title })
    return JSON.stringify(out)
  }
  function openSession(id: string): string { root.openSession(id); return "ok" }
  function continueLast(): string { root.continueLast(); return "ok" }
  function continueLastPrompt(text: string): string { root.continueLast(text); return "ok" }
  function setModel(providerID: string, modelID: string): string {
    var key = root.modelKey(providerID, modelID)
    if (root.findModel(key)) {
      root.selectModel(key)
      return "ok"
    }
    return "missing"
  }
  function command(text: string): string { root.runSlashCommand(text); return "ok" }
  function quick(): string { root.readClipboard("quick"); return "ok" }
  function orchestrate(goal: string): string { root.openOrchestrator("pair", goal); return "ok" }
  function team(goal: string): string { root.openOrchestrator("team", goal); return "ok" }
  function runOrchestrator(mode: string, goal: string): string {
    root.openOrchestrator(mode, goal)
    root.ensureOrchestratorRoles()
    root.startOrchestratedRun({ goal: goal, mode: mode, roles: root.orchestratorRoles, budget: root.orchestratorBudget, concurrency: root.orchestratorConcurrency })
    return "ok"
  }
  function approveRun(): string { root.approveOrchestratorPlan(); return "ok" }
  function resumeRun(): string { root.resumeOrchestrator(); return "ok" }
  function pauseRun(): string { root.pauseOrchestrator(); return "ok" }
  function setRunBudget(value: string): string {
    root.orchestratorBudget = Math.max(0, Number(value) || 0)
    root.saveState()
    return "ok"
  }
  function setRunConcurrency(value: string): string {
    root.orchestratorConcurrency = Math.max(1, Math.min(8, Number(value) || 2))
    root.saveState()
    return "ok"
  }
  function resetRun(): string { root.resetOrchestrator(); return "ok" }
  function runStatus(): string {
    if (!root.activeRun) return "null"
    return JSON.stringify({ id: root.activeRun.id, status: root.activeRun.status, phase: root.activeRun.phase, cost: root.activeRun.cost, tasks: root.activeRun.tasks.length, watch: root.activeRun.watch || [], pollRunning: root.runs.runPollTimer.running, pollBusy: root.runPollBusy, pollTicks: root.runPollTicks, lastPoll: root.lastRunPoll })
  }
  function formStatus(): string {
    return JSON.stringify({ forms: root.pendingForms, permissions: root.pendingPermissions })
  }
  function instanceStatus(): string {
    return JSON.stringify({ leader: root.eventLeader, connected: root.eventConnected, lastEvent: root.lastEventType, lines: root.eventLineCount, lastLine: root.lastEventLine, sessionId: root.sessionId, forms: root.pendingForms.length, permissions: root.pendingPermissions.length })
  }
  function answerForm(json: string): string {
    if (root.pendingForms.length === 0) return "missing"
    var answers = null
    try {
      answers = JSON.parse(json)
    } catch (e) {
      return "invalid-json"
    }
    var checked = root.validateFormAnswer(root.pendingForms[0], answers)
    if (!checked.ok) return JSON.stringify(checked)
    root.submitFormAnswer(root.pendingForms[0], answers)
    return "ok"
  }
  function cancelPendingForm(): string {
    if (root.pendingForms.length === 0) return "missing"
    root.cancelForm(root.pendingForms[0], "Cancelled from CLI")
    return "ok"
  }
}
