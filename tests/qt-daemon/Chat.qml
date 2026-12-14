import QtQuick
import QtTest

DesktopStage {
  id: stage
  // Filled by qt-chat.mjs in its private scratch directory.
  readonly property var fixtureRuntime: null
  TestCase {
    name: "DesktopChat"
    when: windowShown
    readonly property var runtime: stage.fixtureRuntime
    property var setup

    function item(id) {
      const field = findChild(stage.app, id)
      verify(!!field, "Missing " + id)
      return field
    }

    // Only the Process signals are mocked. Use the actual stdin, stdout and
    // command name, and keep the CLI adapter separate from the daemon client.
    function dispatch(op) {
      tryVerify(() => !!setup.active)
      const job = setup.active
      verify(job.inMemory && job.running)
      verify(JSON.stringify(job.command) === JSON.stringify(["yylva", "chat-profile", op]))
      compare(job.stdinEnabled, op !== "show")
      const lines = []
      job.written.connect(line => lines.push(line))
      job.started()
      compare(job.stdinEnabled, false)
      compare(lines.length, op === "show" ? 0 : 1)
      const xhr = new XMLHttpRequest()
      xhr.open("POST", runtime.bridge + "/" + op)
      xhr.setRequestHeader("Authorization", "Bearer " + runtime.bridgeToken)
      xhr.setRequestHeader("Content-Type", "application/json")
      xhr.send(lines[0] || "")
      tryVerify(() => xhr.readyState === XMLHttpRequest.DONE, 6000)
      compare(xhr.status, 200)
      job.stdout.text = xhr.responseText
      job.stdout.streamFinished()
      job.exited(0)
      verify(!setup.active)
      compare(setup.error, "")
    }

    function initTestCase() {
      stage.start(this)
      const panel = stage.panel
      panel.notificationsEnabled = false
      panel.workspaceDirectory = runtime.project
      setup = panel.chatSetup
      dispatch("show")
      verify(setup.invite)
      panel.client.acceptRuntime(runtime)
      verify(panel.client.ready)
      tryCompare(item("configureChat"), "visible", true)
    }

    function configure() {
      item("configureChat").click()
      dispatch("show")
      tryCompare(item("chatSetupPanel"), "visible", true)
      item("chatDestination").chooseGateway("hermes")
      item("setupBase").text = runtime.base
      item("setupModel").text = runtime.model
      item("setupProject").text = runtime.project
      item("setupKey").text = runtime.key
      item("previewInstructions").click()
      dispatch("preview")
      verify(item("instructionText").text === runtime.advice)
      verify(!item("approveInstructions").checked)
      item("approveInstructions").click()
      item("saveSetup").click()
      dispatch("save")
      verify(!item("setupKey").text && setup.profile.has_key)
      keyClick(Qt.Key_Escape)
      tryCompare(setup, "open", false)
      const panel = stage.panel
      tryCompare(panel, "currentModelKey", setup.profile.provider_id + "/" + runtime.model, 10000)
      verify(panel.modelsController.automatic)
      panel.showChat()
      tryCompare(item("chatInput"), "visible", true)
    }

    function visibleItem(parent, matches) {
      if (!parent || !parent.visible || !parent.opacity) return null
      if (matches(parent) && parent.width > 0 && parent.height > 0) {
        const point = parent.mapToItem(stage, 0, 0)
        if (point.x >= 0 && point.x < stage.width && point.y >= 0 && point.y < stage.height) return parent
      }
      for (const child of parent.children) {
        const found = visibleItem(child, matches)
        if (found) return found
      }
      return null
    }

    function pasteImage() {
      // The offscreen Qt platform has its own empty clipboard. Supply only
      // the image helper's result, without running a host clipboard reader.
      const panel = stage.panel
      verify(panel.currentModelSupportsImages())
      item("chatInput").forceActiveFocus()
      keyClick(Qt.Key_V, Qt.ControlModifier)
      const job = panel.media.images.active
      verify(!!job && job.inMemory && job.running)
      compare(job.command, ["yylva", "tui", "--clipboard-image"])
      job.stdout.text = JSON.stringify({
        file: {uri: runtime.image, name: "chat.png", source: {type: "inline"}},
        mime: "image/png", bytes: 68
      })
      job.stdout.streamFinished()
      job.exited(0)
      tryVerify(() => !!visibleItem(panel.panelContent,
        node => node instanceof Image && node.status === Image.Ready && String(node.source) === runtime.image))
    }

    function submit(text) {
      const input = item("chatInput")
      input.forceActiveFocus()
      input.text = text
      keyClick(Qt.Key_Return)
      tryCompare(input, "text", "")
      tryCompare(stage.panel, "busy", false, 15000)
    }

    function shown(prompt, reply) {
      const panel = stage.panel
      compare(panel.errorText, "")
      const messages = panel.messageModel
      verify(messages.count >= 2)
      const user = messages.get(messages.count - 2)
      const agent = messages.get(messages.count - 1)
      compare(user.kind, "user")
      compare(user.body, prompt)
      compare(agent.kind, "assistant")
      compare(agent.body, reply)
      // Verify the visible delegates of the last turn, even after a retry
      // where the same text also exists in an earlier failed turn.
      const list = visibleItem(panel.panelContent, node => node instanceof ListView && node.model === messages)
      verify(!!list)
      function rendered(index, text) {
        const label = visibleItem(list.itemAtIndex(index), node => node instanceof Text && node.text === text)
        if (!label) return false
        const point = label.mapToItem(list, 0, 0)
        return point.y >= 0 && point.y + label.height <= list.height + 1
      }
      tryVerify(() => rendered(messages.count - 2, prompt), 2000, "User message was not displayed")
      tryVerify(() => rendered(messages.count - 1, reply), 2000, "Assistant response was not displayed")
    }

    function test_firstRunThroughRetry() {
      configure()
      const panel = stage.panel
      submit(runtime.prompt)
      shown(runtime.prompt, runtime.answer)
      const id = panel.sessionId
      verify(id.startsWith("ses-ychat-"))
      submit(runtime.followUp)
      verify(panel.errorText.includes("429"), "Expected a sanitized rate limit")
      submit("/retry")
      shown(runtime.followUp, runtime.retryAnswer)
      pasteImage()
      submit(runtime.imagePrompt)
      shown(runtime.imagePrompt, runtime.imageAnswer)
      compare(panel.imageAttachments.length, 0)
      compare(panel.sessionId, id)
    }
  }
}
