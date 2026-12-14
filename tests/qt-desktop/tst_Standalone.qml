import QtQuick
import QtTest
import Quickshell

DesktopStage {
    id: stage

    TestCase {
        name: "DesktopNavigation"
        when: windowShown

        function initTestCase() {
            stage.start(this)
            compare(stage.panel.managerView, "inbox")
        }

        function init() {
            const panel = stage.panel
            panel.resetChat()
            panel.notificationsEnabled = false
            panel.workspaceDirectory = "/fixture/project"
            panel.currentDeviceId = "local"
            stage.app.width = stage.width
        }

        function cleanup() {
            stage.panel.client.ready = false
            stage.panel.busy = false
        }

        // Exercise local composer guards. Keep all transport prerequisites
        // absent, including protocol negotiation and daemon discovery.
        function enableLocalComposer() {
            const client = stage.panel.client
            compare(client.baseUrl, "")
            compare(client.token, "")
            compare(client.protocol, 0)
            stage.panel.chatSetup.loaded = true
            client.ready = true
        }

        function test_draftWhileCheckingConnection() {
            const panel = stage.panel
            enableLocalComposer()
            panel.chatSetup.loaded = false
            panel.modelsController.automatic = true
            panel.setInputText("Wait for my chosen connection")
            panel.sendFromInput()
            compare(panel.panelContent.input.text, "Wait for my chosen connection")
            verify(panel.errorText.includes("connection"))
            compare(panel.messageModel.count, 0)
            panel.chatSetup.loaded = true
        }

        function test_draftOffline() {
            const panel = stage.panel
            panel.setInputText("Offline")
            panel.sendFromInput()
            compare(panel.panelContent.input.text, "Offline")
            verify(!!panel.errorText)
            compare(panel.messageModel.count, 0)
        }

        function test_draftUnsupportedImage() {
            const panel = stage.panel
            enableLocalComposer()
            panel.setInputText("Images")
            panel.currentModel = null
            panel.imageAttachments = [{ name: "example.png", dataUrl: "" }]
            panel.sendFromInput()
            compare(panel.panelContent.input.text, "Images")
            verify(panel.errorText.includes("images"))
            compare(panel.messageModel.count, 0)
            compare(panel.imageAttachments.length, 1)
        }

        function test_queuedPromptsKeepTheirOwnAttachments() {
            const panel = stage.panel
            enableLocalComposer()
            panel.busy = true
            for (const name of ["first", "second"]) {
                panel.attachments = [{ path: name + ".txt", text: name }]
                panel.setInputText("Inspect this file")
                panel.sendFromInput()
                compare(panel.panelContent.input.text, "")
                compare(panel.attachments.length, 0)
            }
            compare(panel.promptQueue.length, 2)
            verify(panel.promptQueue[0].text.includes("first"))
            verify(!panel.promptQueue[0].text.includes("second"))
            verify(panel.promptQueue[1].text.includes("second"))
            panel.attachments = [{ path: "third.txt", text: "third" }]
            panel.composer.finish()
            compare(panel.promptQueue.length, 1)
            compare(panel.attachments[0].path, "third.txt")
        }

        function test_slashAndPaletteArguments() {
            const panel = stage.panel
            const input = panel.panelContent.input
            const palette = panel.panelContent.palette
            const argument = findChild(palette, "commandArgument")
            tryCompare(input, "activeFocus", true)
            keyClick(Qt.Key_Slash)
            compare(input.text, "/")
            verify(!panel.paletteOpen)
            input.insert(input.length, "workspace /fixture/typed path")
            keyClick(Qt.Key_Return)
            tryCompare(panel, "workspaceDirectory", "/fixture/typed path")
            compare(input.text, "")
            panel.setInputText("/workspace")
            keyClick(Qt.Key_Tab)
            tryCompare(panel, "paletteOpen", true)
            tryVerify(() => palette.current?.id === "preset.workspace")
            keyClick(Qt.Key_Return)
            tryCompare(argument, "activeFocus", true)
            keyClick(Qt.Key_Return)
            compare(panel.workspaceDirectory, "/fixture/typed path")
            argument.text = "/fixture/second"
            keyClick(Qt.Key_Return)
            tryCompare(panel, "workspaceDirectory", "/fixture/second")
            tryCompare(panel, "paletteOpen", false)
            compare(input.text, "")
            compare(argument.text, "")
            // The general palette must preserve a partially typed slash draft.
            panel.setInputText("/runs")
            panel.openPalette("commands", "theme.yylva-green")
            tryVerify(() => palette.current?.id === "theme.yylva-green")
            keyClick(Qt.Key_Return)
            tryCompare(panel, "paletteOpen", false)
            compare(input.text, "/runs")
            panel.openPalette("commands", "device.add")
            tryVerify(() => palette.current?.id === "device.add")
            keyClick(Qt.Key_Return)
            tryCompare(argument, "activeFocus", true)
            compare(argument.echoMode, TextInput.Password)
            argument.text = "placeholder"
            keyClick(Qt.Key_Escape)
            tryCompare(argument, "visible", false)
            compare(argument.text, "")
            verify(panel.paletteOpen)
            keyClick(Qt.Key_Escape)
            tryCompare(panel, "paletteOpen", false)
            compare(input.text, "/runs")
        }

        function test_managerCommandsAndSessionRestore() {
            const panel = stage.panel
            panel.runSlashCommand("/runs")
            compare(panel.managerView, "inbox")
            panel.runSlashCommand("/run demo-run")
            compare(panel.managerView, "run")
            compare(panel.managerRunId, "demo-run")
            panel.runSlashCommand("/review demo-review")
            compare(panel.managerView, "review")
            compare(panel.managerReviewId, "demo-review")
            panel.runPaletteItem({ kind: "history", value: "Example" })
            compare(panel.managerView, "chat")
            compare(panel.panelContent.input.text, "Example")
            panel.showInbox()
            panel.openSession("session-a")
            compare(panel.managerView, "chat")
            compare(panel.sessionId, "session-a")
            panel.showInbox()
            panel.sessions.openSession("session-b", true)
            compare(panel.managerView, "inbox")
            compare(panel.sessionId, "session-b")
        }

        function test_keyboardRunSetup_data() { return stage.sizes }
        function test_keyboardRunSetup(data) {
            const panel = stage.panel
            stage.app.width = data.width
            const description = "Keep keyboard focus on the selected file. Verify the review shortcuts."
            panel.openOrchestrator("team", description)
            const goal = findChild(stage.app, "goalInput")
            verify(!!goal)
            tryCompare(goal, "activeFocus", true)
            compare(goal.text, description)
            compare(goal.Accessible.name, "Run goal")
            stage.capture(this, "run-setup-" + data.tag)
            keyClick(Qt.Key_Escape)
            tryCompare(panel, "orchestratorOpen", false)
        }
    }
}
