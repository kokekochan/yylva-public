import QtQuick
import QtTest
import "plugins/yylva/Commands.js" as Commands

// All I/O is the in-memory Quickshell fixture. The real helper has its own
// isolated Rust round-trip tests with the same envelopes and field names.
DesktopStage {
  id: stage
  TestCase {
    id: suite
    name: "ChatSetup"
    when: windowShown
    property var setup
    readonly property string marker: "fixture-only-marker"
    readonly property string project: "/fixture/chosen project"
    readonly property string digest: "f".repeat(64)
    readonly property string base: "https://gateway.example/v1"
    readonly property string model: "fixture/model:latest"
    readonly property string provider: "yylva-chat-" + "0".repeat(32)
    readonly property string instructions: "# Project\nPlan first.\n<b>Plain text</b>\n![x](https://example.invalid/x)"
    function saved() {
      return { kind: "hermes", base_url: base, service_id: "", provider_id: provider, model,
        display_name: "Hermes · gateway.example", has_key: true, project, digest }
    }
    function item(id) {
      const field = findChild(stage.app, id)
      verify(!!field, "Missing " + id)
      return field
    }
    function begin(op) {
      const job = setup.active
      verify(!!job && job.inMemory && job.running)
      compare(job.command, ["yylva", "chat-profile", op])
      const input = op === "preview" || op === "save"
      compare(job.stdinEnabled, input)
      const lines = []
      job.written.connect(line => lines.push(line))
      job.started()
      compare(job.stdinEnabled, false)
      compare(lines.length, input ? 1 : 0)
      if (!input) return
      verify(lines[0].endsWith("\n"))
      compare(lines[0].split("\n").length, 2)
      return JSON.parse(lines[0])
    }
    function finish(output, exitFirst) {
      const job = setup.active
      const code = output.ok ? 0 : 1
      if (exitFirst) job.exited(code)
      job.stdout.text = JSON.stringify(output) + "\n"
      job.stdout.streamFinished()
      if (!exitFirst) job.exited(code)
      verify(!setup.active)
    }
    function shown(profile) {
      begin("show")
      finish({ok: true, profile: profile || null}, true)
      verify(setup.loaded)
      verify(!setup.error)
    }
    function open(profile) {
      stage.panel.openChatSetup()
      tryCompare(setup, "open", true)
      shown(profile)
      tryCompare(item("chatSetupPanel"), "visible", true)
      verify(waitForPolish(stage.app.Window.window))
    }
    function gateway() {
      item("chatDestination").chooseGateway("hermes")
      item("setupBase").text = base
      item("setupModel").text = model
      item("setupProject").text = project
      item("setupKey").text = marker
    }
    function preview() {
      item("previewInstructions").click()
      const request = begin("preview")
      verify(!("api_key" in request) && !("digest" in request))
      compare(request.project, project)
      compare(request.kind, "hermes")
      finish({ok: true, preview: {project, digest, text: instructions}})
      compare(item("instructionText").textFormat, TextEdit.PlainText)
      compare(item("instructionText").text, instructions)
      verify(item("approveInstructions").visible)
      verify(!item("approveInstructions").checked)
    }
    function initTestCase() {
      stage.start(this)
      setup = stage.panel.chatSetup
      tryVerify(() => !!setup.active)
      shown(null)
      verify(setup.invite)
      verify(!setup.open)
    }
    function init() {
      stage.app.width = 1280
      stage.app.height = 800
      stage.panel.currentDeviceId = "local"
      stage.panel.workspaceDirectory = project
      stage.panel.client.ready = false
      stage.panel.resetChat()
      stage.panel.showInbox()
      stage.panel.notificationsEnabled = false
    }
    function cleanup() {
      if (setup.busy) setup.dispose()
      if (setup.open) setup.hide()
      stage.panel.client.ready = false
      stage.panel.paletteOpen = false
    }

    function test_optionalInvite() {
      setup.dismissed = false
      setup.reload()
      shown(null)
      tryCompare(item("setupInvite"), "visible", true)
      stage.capture(suite, "setup-invite")
      item("skipSetup").click()
      verify(!setup.invite)
      stage.panel.saveStateNow()
      verify(JSON.parse(stage.panel.preferences.stateFile.text()).chatSetupDismissed)
      verify(!setup.active)
      verify(Commands.all(stage.panel).some(c => c.id === "chat.setup" && c.shortcut === "/setup"))
      stage.panel.runSlashCommand("/setup " + marker)
      shown(null)
      verify(setup.open)
      verify(!stage.panel.promptHistory.some(s => s.includes(marker)))
      compare(item("setupKey").text, "")
      compare(stage.panel.managerView, "inbox")
      keyClick(Qt.Key_Escape)
      tryCompare(setup, "open", false)
    }

    function test_saveIsLocalAndExplicit() {
      const panel = stage.panel
      panel.openSession("existing")
      panel.setInputText("Local draft")
      open()
      gateway()
      compare(item("setupKey").echoMode, TextInput.Password)
      compare(item("setupKey").passwordMaskDelay, 0)
      verify(!item("setupKey").displayText.includes(marker))
      verify(!item("approveInstructions").visible)
      preview()
      compare(item("setupKey").text, marker)
      item("approveInstructions").click()
      verify(item("approveInstructions").checked)
      stage.capture(suite, "setup-connection")
      item("saveSetup").click()
      const request = begin("save")
      compare(request, {kind: "hermes", base_url: base, model, api_key: marker, project, digest})
      compare(item("setupKey").text, "")
      finish({ok: true, profile: saved()}, true)
      verify(!setup.error)
      compare(setup.profile.provider_id, provider)
      verify(item("chatDestination").keepKey)
      verify(!setup.preview)
      verify(!setup.invite)
      panel.saveStateNow()
      for (const value of [base, digest, marker, instructions])
        verify(!panel.preferences.stateFile.text().includes(value))
      verify(!JSON.stringify(setup.profile).includes(marker))
      keyClick(Qt.Key_N, Qt.ControlModifier)
      compare(panel.sessionId, "existing")
      compare(panel.panelContent.input.text, "Local draft")
      compare(panel.promptQueue.length, 0)
    }

    function test_previewInvalidation() {
      open()
      gateway()
      preview()
      const checkbox = item("approveInstructions")
      checkbox.click()
      item("setupProject").text = project + "/other"
      verify(!setup.preview && !checkbox.checked)
      item("setupProject").text = project
      preview()
      checkbox.click()
      item("setupModel").text = "another"
      verify(!setup.preview && !checkbox.checked)
      compare(item("setupKey").text, "")
      verify(!item("saveSetup").enabled)
      item("setupKey").text = marker
      item("setupBase").text = "https://new.example/v1"
      compare(item("setupKey").text, "")
      item("previewInstructions").click()
      begin("preview")
      item("setupModel").text = "different"
      finish({ok: true, preview: {project, digest, text: instructions}})
      verify(!setup.preview)
      verify(!checkbox.checked)
      for (const kind of ["openclaw", "dot", "anthropic", "openai-compatible", "hermes"]) {
        item("kind-" + kind).click()
        compare(item("chatDestination").kind, kind)
        compare(item("setupModel").text, "")
        compare(item("setupBase").text, "")
        verify(!item("saveSetup").enabled)
      }
    }

    function test_keepRevokeAndForget() {
      open(saved())
      verify(item("revokeInstructions").visible)
      item("saveSetup").click()
      compare(begin("save"), {kind: "hermes", model, base_url: base, provider_id: provider, project, digest})
      finish({ok: true, profile: saved()})
      item("revokeInstructions").click()
      item("saveSetup").click()
      compare(begin("save"), {kind: "hermes", model, base_url: base, provider_id: provider})
      finish({ok: true, profile: Object.assign(saved(), {project: null, digest: null})})
      item("forgetSetup").click()
      verify(!setup.busy)
      item("saveSetup").click()
      begin("clear")
      finish({ok: true, profile: null})
      compare(setup.profile, null)
      verify(!setup.invite)
      verify(!item("saveSetup").enabled)
    }

    function test_localCatalogOnly() {
      const panel = stage.panel
      panel.client.capabilities = {backend: "native"}
      panel.client.ready = true
      panel.rawModels = [{providerID: "demo", id: model, type: "chat"},
        {providerID: provider, id: "other", type: "chat"}]
      panel.modelsLoaded = true
      panel.modelsController.buildModelRows()
      panel.currentModelKey = "demo/" + model
      open()
      const picker = item("setupModelPicker")
      compare(picker.options.length, 1)
      compare(picker.options[0].value, "demo/" + model)
      picker.picked(["demo/" + model])
      stage.capture(suite, "setup-managed")
      item("saveSetup").click()
      compare(begin("save"), {kind: "managed", service_id: "native", provider_id: "demo", model})
      const managed = {kind: "managed", service_id: "native", provider_id: "demo", model,
        project: null, digest: null, has_key: false, base_url: "", display_name: "native · demo"}
      finish({ok: true, profile: managed})
      panel.currentDeviceId = "remote"
      compare(picker.options.length, 0)
      verify(!item("saveSetup").enabled)
      panel.currentDeviceId = "local"
      panel.client.capabilities = {backend: "codex"}
      compare(picker.options.length, 0)
      panel.client.capabilities = {backend: "opencode"}
      // Device changes must invalidate the old catalog. A new endpoint
      // advertising identical model names still cannot assume this default.
      compare(picker.options.length, 0)
      panel.rawModels = [{providerID: "demo", id: model, type: "chat"}]
      panel.modelsLoaded = true
      panel.buildModelRows()
      compare(panel.currentModelKey, "")
      verify(panel.modelsController.unavailable)
      verify(panel.modelsController.wrongService)
      compare(picker.options.length, 1)
      verify(!item("saveSetup").enabled)
    }

    function test_exactProfileAndLateCatalog() {
      const panel = stage.panel
      const catalog = panel.modelsController
      const route = saved()
      const key = provider + "/" + model
      catalog.clearCatalog()
      panel.client.capabilities = {backend: "none"}
      setup.reload()
      shown(route)
      compare(catalog.defaultModelKey, key)
      verify(catalog.unavailable)
      panel.rawModels = [{providerID: "other", id: model}]
      panel.modelsLoaded = true
      panel.buildModelRows()
      verify(catalog.unavailable)
      compare(panel.currentModelRef(), null)
      panel.rawModels = panel.rawModels.concat([{providerID: provider, id: model}])
      panel.providerNames = { [provider]: route.display_name }
      panel.buildModelRows()
      compare(panel.currentModelKey, key)
      compare(panel.currentModelRef(), {providerID: provider, id: model})
      verify(panel.currentModel.display.includes(route.display_name))
      verify(!panel.currentModel.display.includes(provider))
      verify(!catalog.unavailable)
      panel.selectModel("other/" + model)
      compare(panel.currentModelKey, "other/" + model)
      panel.applyChatProfile(route, false)
      compare(panel.currentModelKey, "other/" + model)
      panel.resetChat()
      compare(panel.currentModelKey, key)
      panel.sessionId = "ses-ychat-test"
      panel.selectModel("other/" + model)
      compare(panel.currentModelKey, key)
      verify(panel.errorText.includes("new chat"))
      panel.applyChatProfile(null, true)
      compare(panel.currentModelKey, key)
      panel.resetChat()
      compare(panel.currentModelKey, "")
      compare(panel.currentModelRef(), null)
      verify(catalog.unavailable)
      // Neither a late response nor another reset can choose a replacement.
      panel.buildModelRows()
      panel.resetChat()
      compare(panel.currentModelKey, "")
      verify(catalog.unavailable)
      panel.selectModel("other/" + model)
      compare(panel.currentModelKey, "other/" + model)
      verify(!catalog.unavailable)
      panel.currentDeviceId = "other"
      panel.applyChatProfile(route, false)
      compare(catalog.defaultModelKey, "")
      panel.currentDeviceId = "local"
      compare(catalog.defaultModelKey, key)
      verify(catalog.unavailable)
      panel.applyChatProfile(null, true)
      compare(catalog.defaultModelKey, "")
      compare(panel.currentModelKey, "")
    }

    function test_errorsNeverEchoRejectedValues() {
      open()
      gateway()
      item("saveSetup").click()
      begin("save")
      finish({ok: false, error: "Rejected " + marker}, true)
      verify(!!setup.error && !setup.error.includes(marker))
      compare(item("setupKey").text, "")
      item("reloadSetup").click()
      begin("show")
      finish({ok: true, profile: Object.assign(saved(), {api_key: marker})})
      verify(!setup.loaded && !!setup.error)
      verify(!setup.error.includes(marker))
      compare(item("saveSetup").visible, false)
    }

    function test_cancelBeforeInputAndLatePreview() {
      open()
      gateway()
      item("previewInstructions").click()
      begin("preview")
      finish({ok: true, preview: {project: "/fixture/wrong", digest, text: instructions}})
      verify(!setup.preview && !item("approveInstructions").checked)
      item("saveSetup").click()
      const job = setup.active
      let writes = 0
      job.written.connect(() => ++writes)
      setup.hide()
      verify(!setup.active)
      verify(!job.editor)
      job.started()
      compare(writes, 0)
    }

    function test_noKeyOrApprovalCrossesEndpoints() {
      open(saved())
      const destination = item("chatDestination")
      verify(destination.keepKey)
      for (const address of ["http://gateway.example/v1", "http://127.1:8000", "https://user@example.com",
          "https://gateway.example/?query", "https://gateway.example/#fragment"]) {
        item("setupBase").text = address
        item("setupKey").text = marker
        verify(!destination.keepKey && !item("saveSetup").enabled && !item("previewInstructions").enabled)
      }
      item("setupBase").text = "https://other.example/v1"
      compare(item("setupKey").text, "")
      verify(!item("saveSetup").enabled)
      item("setupKey").text = marker
      item("saveSetup").click()
      compare(begin("save"), {kind: "hermes", base_url: "https://other.example/v1", model, api_key: marker})
      finish({ok: false, error: "Use a separate key for a different endpoint."})
      verify(setup.error.includes("separate key"))
    }

    function test_keyFocusCannotRouteShortcutsToChat() {
      stage.app.width = 360
      stage.app.height = 480
      open()
      gateway()
      tryCompare(item("setupScrollBar"), "visible", true)
      item("setupKey").forceActiveFocus()
      tryVerify(() => item("setupScroll").contentItem.contentY > 0)
      keyClick(Qt.Key_P, Qt.ControlModifier | Qt.ShiftModifier)
      verify(!stage.panel.paletteOpen)
      keyClick(Qt.Key_Escape)
      tryCompare(setup, "open", false)
      verify(!setup.busy && !setup.preview)
      compare(stage.panel.managerView, "inbox")
    }

    function test_loopbackAndNarrowLayout_data() {
      return [360, 420, 799, 804, 1000].map(width => ({ tag: String(width), width }))
    }
    function test_loopbackAndNarrowLayout(data) {
      stage.app.width = data.width
      stage.app.height = data.width === 360 ? 480 : 800
      open()
      gateway()
      item("setupBase").text = "http://localhost:9000"
      verify(!item("saveSetup").enabled)
      item("setupBase").text = "http://[::1]:8000/v1"
      verify(item("saveSetup").enabled)
      verify(waitForPolish(stage.app.Window.window))
      const dialog = item("chatSetupPanel")
      for (const id of ["setupBase", "setupKey", "setupProject", "saveSetup", "closeSetup"]) {
        const field = item(id)
        const x = field.mapToItem(dialog, 0, 0).x
        verify(x >= 0 && x + field.width <= dialog.width, id + " extends beyond the setup panel")
      }
      if (data.width === 360 || data.width === 420) stage.capture(suite, "setup-" + data.tag)
      item("saveSetup").click()
      compare(begin("save"), {kind: "hermes", base_url: "http://[::1]:8000/v1", model})
      finish({ok: false, error: "Use an HTTPS API base."})
      verify(setup.error.includes("HTTPS"))
    }
  }
}
