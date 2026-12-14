import QtQuick
import QtTest

DesktopStage {
  id: stage

  // Use the real panel and Api.js. Session details, prompts and mutations
  // stop at this in-memory daemon double.
  QtObject {
    id: daemon
    readonly property bool ready: true
    property var model
    property var creates: []
    property var actions: []
    property var prompts: []
    property bool defer: false
    property var reply: null

    function sessionAction(session, action, payload, done) {
      if (action === "get") return done(true, 200, { id: session, model, status: "idle" }, "")
      if (action === "context.usage") return done(true, 200, {}, "")
      if (action === "forms.get" || action === "permissions.get") return done(true, 200, [], "")
      actions.push({ session, action, payload })
      done(true, 200, true, "")
    }
    function listSessions(limit, device, done) { done(true, 200, { sessions: [] }, "") }
    function messages(id, limit, order, device, done) { done(true, 200, { messages: [] }, "") }
    function createSession(spec, done) {
      creates.push(spec)
      if (defer) reply = done
      else done(true, 200, "created-" + creates.length, "")
    }
    function continueSession(session, text, files, device, done) {
      prompts.push({ session, text, device })
      done(true, 200, true, "")
    }
  }

  TestCase {
    name: "DesktopRouteResume"
    when: windowShown
    readonly property var panel: stage.panel
    readonly property var catalog: panel?.modelsController
    readonly property string provider: "yylva-chat-" + "0".repeat(32)
    readonly property var plan: ({ providerID: "amazon-bedrock", id: "us.anthropic.claude-sonnet-4-5" })
    readonly property var gateway: ({ providerID: provider, id: "fixture/sonnet" })
    readonly property var alternative: ({ providerID: "openai", id: "gpt-5" })

    function initTestCase() {
      stage.start(this)
      if (panel.chatSetup.busy) panel.chatSetup.dispose()
      compare(panel.client.protocol, 0)
      compare(panel.client.baseUrl, "")
    }
    function init() {
      daemon.creates = []
      daemon.actions = []
      daemon.prompts = []
      daemon.defer = false
      daemon.reply = null
      panel.resetChat()
      panel.currentDeviceId = "local"
      panel.workspaceDirectory = "/fixture/project"
      panel.notificationsEnabled = false
      panel.client.capabilities = { backend: "opencode" }
      panel.client.ready = true
      panel.api.setClient(daemon)
      panel.chatSetup.loaded = true
      panel.applyChatProfile(null, false)
      panel.sessionModels = {}
      panel.favoriteModels = []
      catalog.clearCatalog()
    }
    function cleanup() {
      panel.api.setClient(null)
      panel.client.ready = false
      panel.jobs.jobTimer.stop()
      panel.backgroundJobs = []
      panel.resetChat()
    }
    function load(options) {
      panel.rawModels = options
      panel.modelsLoaded = true
      catalog.loadModels()
    }
    function key(model) { return model.providerID + "/" + model.id }

    function test_resume_data() {
      return [
        { tag: "terminal-gateway", id: "ses-ychat-terminal", model: gateway },
        { tag: "plan-stale-cache", id: "plan-session", model: plan, previous: "legacy/replaced" }
      ]
    }
    function test_resume(data) {
      load([data.model])
      daemon.model = data.model
      if (data.previous) panel.sessionModels[data.id] = data.previous
      compare(panel.currentModelKey, key(data.model))
      // Re-reading an already selected session can keep its visible key.
      if (data.previous) panel.sessionId = data.id
      panel.openSession(data.id)
      compare(panel.sessionModels[data.id], key(data.model))
      compare(panel.currentModelRef(), data.model)
      compare(panel.messageModel.count, 0)
      // Preferences can be reloaded from disk after the session was read.
      panel.sessionModels = {}
      panel.setInputText("Continue the plan")
      panel.sendFromInput()
      compare(daemon.creates.length, 0)
      compare(daemon.actions.length, 0)
      compare(daemon.prompts, [{ session: data.id, text: "Continue the plan", device: "local" }])
    }

    function test_switchSessionsWithoutBorrowingLastLabel() {
      const nested = { providerID: "host", id: "vendor/Model/v1" }
      load([plan, nested])
      panel.selectModel(key(plan))
      daemon.model = key(nested)
      panel.openSession("nested-model")
      compare(panel.currentModelRef(), nested)
      daemon.model = null
      panel.openSession("service-default")
      compare(panel.currentModelKey, "")
      compare(panel.currentModelRef(), null)
      panel.resetChat()
      compare(panel.currentModelKey, catalog.choices[0].value)
    }

    function blockedActions() {
      panel.runSlashCommand("/skill fixture")
      verify(!!panel.errorText)
      panel.runPaletteItem({ kind: "opencode-command", value: "fixture" })
      verify(!!panel.errorText)
      panel.startBackground("Check this", "Background")
      verify(!!panel.errorText)
      compare(daemon.creates.length, 0)
      compare(daemon.actions.length, 0)
      compare(daemon.prompts.length, 0)
    }
    function test_confirmOnlyModelWhenSetupFails() {
      panel.chatSetup.loaded = false
      load([plan])
      compare(panel.currentModelKey, key(plan))
      verify(catalog.automatic)
      panel.setInputText("Use this model")
      panel.sendFromInput()
      verify(panel.errorText.includes("choose a model"))
      compare(panel.panelContent.input.text, "Use this model")
      blockedActions()
      panel.runSlashCommand("/model " + key(plan))
      verify(!catalog.automatic)
      compare(panel.errorText, "")
      panel.sendFromInput()
      compare(daemon.creates.length, 1)
      compare(daemon.creates[0].model, plan)
      compare(daemon.prompts[0].text, "Use this model")
    }
    function test_unavailableSavedModel() {
      load([alternative])
      panel.applyChatProfile({ kind: "managed", provider_id: plan.providerID, model: plan.id,
        service_id: "opencode" }, false)
      verify(catalog.unavailable)
      compare(panel.currentModelRef(), null)
      blockedActions()
      panel.selectModel(key(alternative))
      panel.runSlashCommand("/skill fixture")
      compare(daemon.creates.length, 1)
      compare(daemon.creates[0].model, alternative)
      compare(daemon.actions[0].action, "skill")
    }
    function test_chatOnlyRejectsTools() {
      load([gateway, alternative])
      panel.selectModel(key(gateway))
      blockedActions()
      panel.compareModels("Check this")
      compare(daemon.creates.length, 0)
      panel.setAgent("builder")
      compare(panel.currentAgent, "")
      daemon.model = gateway
      panel.openSession("ses-ychat-terminal")
      blockedActions()
      panel.setAgent("builder")
      compare(daemon.actions.length, 0)
    }
    function test_comparisonSkipsChatOnlyPartner() {
      panel.favoriteModels = [{ providerID: provider, modelID: gateway.id }]
      load([gateway, plan, alternative])
      compare(panel.currentModelKey, key(gateway))
      panel.selectModel(key(plan))
      panel.compareModels("Check this")
      compare(daemon.creates.map(o => key(o.model)), [key(plan), key(alternative)])
    }
    function test_delayedCommandCannotFollowChangedSelection() {
      load([plan, alternative])
      panel.selectModel(key(plan))
      daemon.defer = true
      panel.workspace.runOpenCodeCommand("check", "")
      compare(daemon.creates.length, 1)
      compare(daemon.creates[0].model, plan)
      panel.selectModel(key(alternative))
      daemon.reply(true, 200, "old-session", "")
      compare(panel.sessionId, "")
      compare(panel.currentModelKey, key(alternative))
      compare(daemon.actions.length, 0)
      verify(panel.errorText.includes("destination changed"))
    }
  }
}
