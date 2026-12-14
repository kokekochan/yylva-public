import QtQuick
import QtTest
import "plugins/yylva/Commands.js" as Commands
import "plugins/yylva/Orchestrator.js" as RunForm

DesktopStage {
  id: stage

  QtObject {
    id: server
    readonly property bool ready: true
    property var sent: null
    property var reply: null
    property var modelsReply: null
    property var providersReply: null
    function catalog(kind, directory, device, callback) {
      if (kind === "providers") providersReply = callback
      if (kind === "models") modelsReply = callback
    }
    function sessionAction(session, action, payload, callback) {
      sent = { session: session, action: action, payload: payload }
      reply = callback
    }
  }

  TestCase {
    id: suite
    name: "DesktopModelRoutes"
    when: windowShown
    readonly property var sizes: stage.sizes.concat([{ tag: "compact", width: 360 }])
    readonly property string sonnet: "claude-sonnet-4-5"
    readonly property string direct: "anthropic/" + sonnet
    readonly property string us: "amazon-bedrock/us.anthropic." + sonnet
    readonly property string eu: "amazon-bedrock/eu.anthropic." + sonnet
    readonly property string gateway: "corp-gateway/gpt-5"
    readonly property string personal: "yylva-chat-lab/gpt-5"
    readonly property var catalog: stage.panel?.modelsController
    function initTestCase() { stage.start(this) }
    function init() {
      const panel = stage.panel
      panel.currentDeviceId = "local"
      panel.resetChat()
      panel.workspaceDirectory = "/fixture/project"
      panel.notificationsEnabled = false
      catalog.clearCatalog()
      catalog.defaultModelKey = ""
      catalog.modelFile.setText("{}")
      catalog.effortFile.setText("{}")
      panel.favoriteModels = []
      panel.collapsedProviders = {}
      panel.regionChoices = {}
      panel.orchestratorRoles = { orchestrator: direct, executor: us, verifier: eu, workers: [direct, gateway] }
      panel.providerNames = { "amazon-bedrock": "Anthropic", "corp-gateway": "OpenAI" }
      const variants = [{ id: "low" }, { id: "high" }]
      panel.rawModels = [
        { providerID: "anthropic", id: sonnet, variants: variants },
        { providerID: "amazon-bedrock", id: "us.anthropic." + sonnet, variants: variants },
        { providerID: "amazon-bedrock", id: "eu.anthropic." + sonnet, variants: variants },
        { providerID: "amazon-bedrock", id: "eu.anthropic." + sonnet },
        { providerID: "amazon-bedrock", id: "global.openai.gpt-5" },
        { providerID: "openai", modelID: "gpt-5" },
        { providerID: "corp-gateway", id: "gpt-5" },
        { providerID: "corp-gateway", id: "Vendor/Model/v1" },
        { providerID: "yylva-chat-lab", id: "gpt-5" },
        { providerID: "legacy", id: "disabled", enabled: false }
      ]
      panel.modelsLoaded = true
      catalog.loadModels()
      panel.selectModel(us)
    }
    function cleanup() {
      stage.panel.api.setClient(null)
      stage.panel.orchestratorOpen = false
      stage.panel.paletteOpen = false
      stage.app.width = stage.width
      stage.panel.sessionId = ""
      stage.panel.resetChat()
    }
    function snapshot(name, data) {
      wait(100)
      stage.capture(suite, name + "-" + data.tag)
    }

    function test_exactRoutesAndSearch() {
      const panel = stage.panel
      compare(catalog.choices.length, 8)
      compare(panel.orchestratorModelChoices.length, 7)
      compare(panel.findModel(direct).route, "Anthropic")
      compare(panel.findModel(us).route, "Amazon Bedrock · US")
      compare(panel.findModel(eu).route, "Amazon Bedrock · EU")
      compare(panel.findModel(us).label, panel.findModel(direct).label)
      compare(panel.findModel("amazon-bedrock/global.openai.gpt-5").route, "Amazon Bedrock · Global")
      compare(panel.findModel("openai/gpt-5").route, "OpenAI")
      verify(panel.findModel(gateway).route.includes("corp-gateway"))
      compare(panel.findModel("legacy/disabled"), null)
      verify(panel.isModelSelected(panel.findModel(us)))
      verify(!panel.isModelSelected(panel.findModel(eu)))
      panel.cycleRegion(panel.findModel(us))
      compare(panel.currentModelKey, eu)
      panel.selectEffort("high")
      compare(panel.currentModelRef(), { providerID: "amazon-bedrock", id: "eu.anthropic." + sonnet, variant: "high" })
      panel.selectModel(us)
      compare(panel.currentModelRef(), { providerID: "amazon-bedrock", id: "us.anthropic." + sonnet })
      panel.runSlashCommand("/model corp-gateway/Vendor/Model/v1")
      compare(panel.currentModelRef(), { providerID: "corp-gateway", id: "Vendor/Model/v1" })
      panel.setAllProvidersCollapsed(true)
      verify(panel.allProvidersCollapsed())
      compare(panel.modelRows.filter(row => row.kind === "model").length, 0)
      catalog.filterModels("eu sonnet bedrock")
      compare(panel.modelRows.filter(row => row.kind === "model").map(row => row.value), [eu])
      compare(Commands.search(panel, "bedrock EU sonnet", "models").map(row => row.value), [eu])
      compare(Commands.search(panel, "gpt-5", "models").length, 4)
      catalog.filterModels("")
    }

    function test_absentRecentAndDefault() {
      const panel = stage.panel
      catalog.modelFile.setText(JSON.stringify({ recent: [
        { providerID: "missing", modelID: "gone" },
        { providerID: "legacy", modelID: "disabled" },
        { providerID: "amazon-bedrock", modelID: "eu.anthropic." + sonnet }
      ] }))
      catalog.loadModels()
      compare(panel.findModel("missing/gone"), null)
      compare(panel.findModel("legacy/disabled"), null)
      compare(panel.modelRows[1].value, eu)
      compare(catalog.choices.filter(row => row.value === eu).length, 1)
      catalog.defaultModelKey = "missing/gone"
      verify(!catalog.restoreDefault())
      verify(catalog.unavailable)
      compare(panel.currentModelKey, "")
      compare(panel.currentModelRef(), null)
      panel.selectModel(us)
      verify(!catalog.unavailable)
      catalog.defaultModelKey = eu
      verify(catalog.restoreDefault())
      compare(panel.currentModelKey, eu)
      panel.rawModels = panel.rawModels.filter(row => row.providerID !== "amazon-bedrock")
      panel.buildModelRows()
      verify(catalog.unavailable)
      compare(catalog.missingKey, eu)
      catalog.defaultModelKey = ""
      verify(!catalog.restoreDefault())
      verify(catalog.unavailable)
      compare(panel.currentModelKey, eu)
      panel.currentDeviceId = "remote"
      compare(catalog.choices.length, 0)
      compare(panel.currentModelRef(), null)
    }

    function test_oldRefreshCannotReassignProvider() {
      const panel = stage.panel
      panel.api.setClient(server)
      catalog.refreshModels()
      const oldModels = server.modelsReply
      const oldProviders = server.providersReply
      catalog.refreshModels()
      server.modelsReply(true, 200, [{providerID: "corp-gateway", id: "gpt-5"}], "")
      server.providersReply(true, 200, [{id: "corp-gateway", name: "Team"}], "")
      panel.selectModel(gateway)
      oldProviders(true, 200, [{id: "corp-gateway", name: "Legacy"}], "")
      oldModels(true, 200, [{providerID: "openai", id: "gpt-5"}], "")
      compare(panel.currentModelKey, gateway)
      compare(panel.currentModel.route, "corp-gateway · Team")
      verify(!catalog.unavailable)
      compare(catalog.choices.map(o => o.value), [gateway])
    }

    function test_switchWaitsForConfirmation() {
      const panel = stage.panel
      panel.api.setClient(server)
      panel.sessionId = "demo-session"
      panel.messageModel.append({ who: "You", body: "Test", kind: "user", images: [] })
      panel.selectModel(direct)
      compare(panel.currentModelKey, us)
      compare(server.sent.action, "model")
      compare(server.sent.payload.model, { providerID: "anthropic", id: sonnet })
      verify(catalog.unavailable)
      server.reply(false, 503, null, "Refused")
      compare(panel.errorText, "Refused")
      compare(panel.currentModelKey, us)
      compare(panel.messageModel.count, 1)
      panel.selectModel(eu)
      server.reply(true, 200, {}, "")
      compare(panel.currentModelKey, eu)
      verify(panel.messageModel.get(1).body.includes("Amazon Bedrock · EU"))
      panel.selectModel(direct)
      const late = server.reply
      panel.sessionId = "different-session"
      late(true, 200, {}, "")
      compare(panel.currentModelKey, eu)
      verify(!catalog.unavailable)
      catalog.syncSessionModel({ providerID: "anthropic", id: sonnet })
      verify(panel.messageModel.get(2).body.includes("Anthropic"))
      panel.syncMessages({data: [{
        type: "assistant", id: "a", model: {providerID: "amazon-bedrock", id: "us.anthropic." + sonnet},
        content: [{ type: "text", text: "OK" }]
      }]})
      verify(panel.messageModel.get(0).who.includes("Amazon Bedrock · US"))
    }

    function test_transcriptRefreshRetainsProviderAndImages() {
      const panel = stage.panel
      const item = { id: "a", type: "assistant", content: [{ type: "text", text: "Hi" }] }
      const page = { data: [item] }
      panel.syncMessages(page)
      panel.syncMessages(page)
      compare(panel.messageModel.count, 1)
      compare(panel.messageModel.get(0).body, "Hi")
      compare(panel.messageModel.get(0).who, panel.i18n.t("agent"))
      item.model = { providerID: "anthropic", id: sonnet }
      panel.syncMessages(page)
      verify(panel.messageModel.get(0).who.includes("Anthropic"))
      item.model = { providerID: "amazon-bedrock", id: "eu.anthropic." + sonnet }
      panel.syncMessages(page)
      verify(panel.messageModel.get(0).who.includes("Amazon Bedrock · EU"))
      item.content[0].text = "OK"
      item.files = [{
        name: "dot.png",
        uri: "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII="
      }]
      panel.syncMessages(page)
      verify(waitForPolish(stage.app.Window.window))
      compare(panel.messageModel.get(0).body, "OK")
      compare(panel.messageModel.get(0).images.count, 1)
      compare(panel.messageModel.get(0).images.get(0).name, "dot.png")
      item.files = []
      panel.syncMessages(page)
      panel.syncMessages(page)
      compare(panel.messageModel.get(0).images.count, 0)
    }

    function test_ambiguousNamesOpenPalette_data() { return sizes }
    function test_ambiguousNamesOpenPalette(data) {
      const panel = stage.panel
      stage.app.width = data.width
      panel.runSlashCommand("/model sonnet")
      compare(panel.currentModelKey, us)
      tryCompare(panel, "paletteOpen", true)
      const palette = panel.panelContent.palette
      const search = findChild(palette, "commandSearch")
      tryCompare(search, "activeFocus", true)
      tryCompare(palette, "mode", "models")
      tryVerify(() => palette.items.length === 3)
      snapshot("providers-palette", data)
      search.text = "sonnet EU"
      keyClick(Qt.Key_Return)
      tryCompare(panel, "currentModelKey", eu)
      compare(panel.paletteOpen, false)
    }

    function test_composerPicker_data() { return sizes }
    function test_composerPicker(data) {
      const panel = stage.panel
      stage.app.width = data.width
      const button = findChild(stage.app, "modelPicker")
      const route = findChild(button, "routeProvider")
      tryCompare(route, "text", "Amazon Bedrock · US")
      verify(waitForPolish(stage.app.Window.window))
      verify(route.visible && !route.truncated)
      verify(button.Accessible.name.includes("Amazon Bedrock · US"))
      const effort = findChild(stage.app, "effortPicker")
      compare(effort.height, button.height)
      verify(effort.height <= 48)
      snapshot("providers-chat", data)
      button.click()
      tryVerify(() => stage.app.Window.window.activeFocusItem?.objectName === "modelSearch")
      const search = stage.app.Window.window.activeFocusItem
      snapshot("providers-menu", data)
      search.text = "bedrock eu"
      keyClick(Qt.Key_D, Qt.ControlModifier)
      verify(panel.isFavorite(panel.findModel(eu)))
      keyClick(Qt.Key_Return)
      tryCompare(panel, "currentModelKey", eu)
      tryCompare(panel.panelContent.input, "activeFocus", true)
      keyClick(Qt.Key_E, Qt.ControlModifier)
      tryVerify(() => !panel.panelContent.input.activeFocus)
      keyClick(Qt.Key_Down)
      keyClick(Qt.Key_Return)
      tryCompare(panel.currentModel, "variant", "low")
    }

    function test_runRoutes_data() { return sizes }
    function test_runRoutes(data) {
      const panel = stage.panel
      stage.app.width = data.width
      panel.workspaceDirectory = "/projects/atlas"
      panel.openOrchestrator("team", "Route waiting runs to the inbox")
      const executor = findChild(stage.app, "role-executor")
      const button = findChild(executor, "rolePicker")
      const route = findChild(button, "routeProvider")
      tryCompare(route, "text", "Amazon Bedrock · US")
      verify(waitForPolish(stage.app.Window.window))
      verify(route.visible && !route.truncated)
      verify(button.Accessible.name.includes("Amazon Bedrock · US"))
      const workers = findChild(stage.app, "role-workers")
      verify(workers.picks.some(o => o.route === "Anthropic"))
      verify(workers.picks.some(o => o.value === gateway))
      snapshot("providers-roles", data)
      button.click()
      tryVerify(() => stage.app.Window.window.activeFocusItem?.objectName === "roleModelSearch")
      const search = stage.app.Window.window.activeFocusItem
      snapshot("providers-role-menu", data)
      const rightEdge = search.mapToItem(stage.app, search.width, 0).x
      verify(rightEdge <= data.width, "Role picker extends to " + rightEdge + "px at " + data.width)
      search.text = direct
      keyClick(Qt.Key_Return)
      tryCompare(panel.orchestratorRoles, "executor", direct)
      keyClick(Qt.Key_Escape)
      tryCompare(panel, "orchestratorOpen", false)
    }

    function test_removeMissingWorkerAndKeepOthers() {
      const panel = stage.panel
      panel.setOrchestratorWorkers(["removed/gone", direct])
      panel.openOrchestrator("team", "Check worker routes")
      const workers = findChild(stage.app, "role-workers")
      const button = findChild(workers, "rolePicker")
      verify(button.Accessible.name.includes("Unavailable"))
      button.click()
      tryVerify(() => stage.app.Window.window.activeFocusItem?.objectName === "roleModelSearch")
      const search = stage.app.Window.window.activeFocusItem
      search.text = "removed/gone"
      keyClick(Qt.Key_Return)
      compare(panel.orchestratorRoles.workers, [direct])
      search.text = "Bedrock EU"
      keyClick(Qt.Key_Return)
      compare(panel.orchestratorRoles.workers, [direct, eu])
      keyClick(Qt.Key_Escape)
      tryCompare(workers, "popupOpen", false)
      verify(panel.orchestratorOpen)
      verify(button.Accessible.name.includes("Amazon Bedrock · EU"))
      verify(button.Accessible.name.includes("Anthropic"))
    }

    function test_duplicateAliasRevisionsStayDistinct() {
      const panel = stage.panel
      const older = sonnet + "-20250929-v1:0"
      const newer = sonnet + "-20260929-v1:0"
      panel.rawModels = [
        { providerID: "host", id: older },
        { providerID: "host", id: newer }
      ]
      panel.buildModelRows()
      compare(catalog.choices.length, 2)
      verify(catalog.choices[0].display !== catalog.choices[1].display)
      panel.selectModel("host/" + older)
      compare(panel.currentModelRef().id, older)
      panel.selectModel("host/" + newer)
      compare(panel.currentModelRef().id, newer)
    }

    function test_codexRunsUseDedicatedProfile() {
      const roles = { orchestrator: personal, executor: us, verifier: eu, workers: [direct] }
      const profile = RunForm.profileDefault({ capabilities: { backend: "codex" } }, [])
      verify(profile)
      verify(!RunForm.profileDefault({ capabilities: { backend: "opencode" } }, []))
      verify(!RunForm.profileDefault({}, []))
      compare(RunForm.roleProblem("local", "team", roles, [], profile), "")
      verify(!!RunForm.roleProblem("remote", "team", roles, [], profile))
      compare(RunForm.visibleRoles("team", roles, profile),
        { orchestrator: "", executor: "", verifier: "", workers: [] })
      const panel = stage.panel
      const previous = panel.client.capabilities
      try {
        panel.orchestratorModelChoices = []
        panel.client.capabilities = { backend: "codex" }
        panel.openOrchestrator("team", "Use the configured model")
        verify(waitForPolish(stage.app.Window.window))
        compare(findChild(stage.app, "role-orchestrator").visible, false)
      } finally {
        panel.client.capabilities = previous
      }
    }

    function test_rolesNeverSubstituteUnavailableOrChatOnly() {
      const panel = stage.panel
      panel.setOrchestratorRole("executor", personal)
      panel.openOrchestrator("team", "No implicit reroutes")
      compare(panel.orchestratorRoles.executor, personal)
      const roles = panel.orchestratorRoles
      const choices = panel.orchestratorModelChoices
      verify(!choices.some(o => o.value === personal))
      verify(RunForm.roleProblem("local", "team", roles, choices).includes("executor"))
      verify(RunForm.roleProblem("remote", "plan", roles, choices).includes("This device"))
      compare(RunForm.visibleRoles("plan", roles).executor, "")
      compare(RunForm.visibleRoles("pair", roles).workers.length, 0)
      compare(RunForm.visibleRoles("pair", roles).verifier, eu)
    }
  }
}
