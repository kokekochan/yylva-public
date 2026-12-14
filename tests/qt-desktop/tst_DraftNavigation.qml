import QtQuick
import QtTest

DesktopStage {
  id: stage
  TestCase {
    name: "DraftNavigation"
    when: windowShown
    function initTestCase() { stage.start(this) }
    function init() {
      const panel = stage.panel
      panel.currentDeviceId = "local"
      panel.workspaceDirectory = "/fixture/one"
      panel.resetChat()
      panel.composer.drafts = []
      panel.sessionDevices = {}
    }

    function test_freshChatAndRestore() {
      const panel = stage.panel
      const input = panel.panelContent.input
      panel.sessionId = "previous"
      panel.pendingDeleteId = panel.sessionId
      panel.busy = true
      panel.setInputText("Review this fixture")
      input.cursorPosition = 3
      panel.attachments = [{ path: "note", text: "private example" }]
      panel.imageAttachments = [{ name: "sample.png", dataUrl: "" }]
      const serial = panel.requestSerial
      panel.showInbox()
      panel.resetChat()
      compare(panel.managerView, "chat")
      verify(panel.restoreDone)
      compare(panel.pendingDeleteId, "")
      verify(panel.requestSerial > serial)
      compare(panel.sessionId, "")
      compare(panel.busy, false)
      compare(panel.attachments.length, 0)
      compare(panel.imageAttachments.length, 0)
      compare(input.text, "")
      compare(panel.composer.restorableDraft.session, "previous")
      panel.setInputText("A different draft")
      compare(panel.composer.restorableDraft, null)
      panel.composer.restoreDraft()
      compare(input.text, "A different draft")
      panel.clearInput()
      panel.composer.restoreDraft()
      compare(panel.sessionId, "previous")
      compare(input.text, "Review this fixture")
      compare(input.cursorPosition, 3)
      compare(panel.attachments[0].text, "private example")
      compare(panel.imageAttachments[0].name, "sample.png")
      compare(panel.promptQueue.length, 0)
      compare(panel.composer.drafts.length, 0)
    }

    function test_draftsNeverFollowTheWrongSession() {
      const panel = stage.panel
      panel.openSession("source")
      panel.setInputText("Local")
      panel.openSession("other")
      compare(panel.panelContent.input.text, "")
      compare(panel.composer.restorableDraft, null)
      panel.openSession("source")
      compare(panel.panelContent.input.text, "")
      compare(panel.composer.restorableDraft.text, "Local")
      panel.workspaceDirectory = "/fixture/two"
      compare(panel.composer.restorableDraft, null)
      panel.workspaceDirectory = "/fixture/one"
      panel.currentDeviceId = "remote"
      compare(panel.composer.restorableDraft, null)
      panel.currentDeviceId = "local"
      panel.sessionDevices = {source: "another"}
      compare(panel.composer.restorableDraft, null)
    }

    function test_deviceChangeParksUnsentText() {
      const panel = stage.panel
      panel.setInputText("Keep this local")
      panel.connection.selectDevice("fixture")
      compare(panel.panelContent.input.text, "")
      compare(panel.composer.restorableDraft, null)
      panel.connection.selectDevice("local")
      panel.composer.restoreDraft()
      compare(panel.panelContent.input.text, "Keep this local")
    }

    function test_disconnectedDraftKeepsItsSession() {
      const panel = stage.panel
      panel.openSession("pending")
      panel.setInputText("Check the old work")
      panel.connection.resetConnectionState()
      compare(panel.sessionId, "")
      compare(panel.panelContent.input.text, "")
      compare(panel.composer.restorableDraft.session, "pending")
      panel.composer.restoreDraft()
      compare(panel.sessionId, "pending")
      compare(panel.panelContent.input.text, "Check the old work")
    }

    function test_localBoundedRecovery() {
      const panel = stage.panel
      for (const text of ["/auth example", "/device-add test kind url placeholder", "password=placeholder"]) {
        panel.setInputText(text)
        panel.resetChat()
        compare(panel.composer.restorableDraft, null)
      }
      for (let i = 0; i < 10; ++i) {
        panel.setInputText("Unsent fixture " + i)
        panel.resetChat()
      }
      compare(panel.composer.drafts.length, 8)
      verify(!panel.promptHistory.some(text => text.includes("Unsent fixture")))
      panel.saveStateNow()
      verify(!panel.preferences.stateFile.text().includes("Unsent fixture"))
      panel.composer.restoreDraft()
      compare(panel.panelContent.input.text, "Unsent fixture 9")
    }
  }
}
