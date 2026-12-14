import QtQuick
import QtTest
import Quickshell
import qs.Commons as Commons

DesktopStage {
    id: stage

    AgentExamples { id: examples }
    TestCase {
        name: "Desktop"
        when: windowShown

        function initTestCase() { stage.start(this) }
        function init() {
            stage.app.width = stage.width
            stage.app.usageOpen = false
            stage.panel.currentDeviceId = "local"
            stage.panel.workspaceDirectory = Quickshell.env("HOME")
            stage.panel.resetChat()
            stage.panel.notificationsEnabled = false
        }

        function test_defaultPlanAndGreenRim_data() { return stage.sizes }
        function test_defaultPlanAndGreenRim(data) {
            const panel = stage.panel
            compare(panel.currentAgent, "plan")
            compare(panel.currentDeviceId, "local")
            compare(panel.serviceReady, false)
            compare(Commons.Color.accent.toString(), "#cb1823")
            compare(panel.brandColor.toString(), "#5eea8c")
            stage.app.width = data.width
            checkGreenRim(stage.capture(this, "desktop-" + data.tag))
        }

        function test_systemThemeReachesEveryRimAndTheTaskIcon() {
            const panel = stage.panel
            panel.themePalette = {accent:"#cb1823", foreground:"#eeeeee", background:"#111111"}
            panel.setThemeMode("system")
            tryCompare(panel, "themeMode", "system")
            compare(panel.tokens.accent.toString(), "#cb1823")
            compare(panel.tokens.background.toString(), "#111111")
            const image = stage.capture(this, "desktop-system")
            compare(image.pixel(0,0).toString(), "#cb1823")
            panel.appearance.painted = ""
            Quickshell.commands = []
            panel.appearance.applyBrand()
            compare(Quickshell.commands, [["yylva","icons","--theme-accent","CB1823"]])
            stage.app.usageOpen = true
            const loader = findChild(stage.app, "usageLoader")
            tryCompare(loader, "status", Loader.Ready)
            compare(loader.item.accent.toString(), "#cb1823")
            panel.themePalette = {accent:"#2348ca"}
            compare(loader.item.accent.toString(), "#2348ca")
            panel.setThemeMode("yylva-green")
            compare(loader.item.accent.toString(), "#5eea8c")
            panel.themePalette = {}
            stage.app.usageOpen = false
        }

        function checkGreenRim(shot) {
            for (let i = 0; i < 2; ++i) {
                for (let x = 0; x < shot.width; x += 16) {
                    compare(shot.pixel(x, i).toString(), "#5eea8c")
                    compare(shot.pixel(x, shot.height - 1 - i).toString(), "#5eea8c")
                }
                for (let y = 0; y < shot.height; y += 16) {
                    compare(shot.pixel(i, y).toString(), "#5eea8c")
                    compare(shot.pixel(shot.width - 1 - i, y).toString(), "#5eea8c")
                }
            }
        }

        // Exercise the standalone host as well as the unframed panel in tst_Agents.
        function test_agentsWindow_data() { return stage.sizes }
        function test_agentsWindow(data) {
            stage.app.width = data.width
            compare(Commons.Color.accent.toString(), "#cb1823")
            const loader = findChild(stage.app, "usageLoader")
            verify(!!loader)
            const previous = stage.panel.managerView
            keyClick(Qt.Key_4, Qt.ControlModifier)
            tryCompare(stage.app, "usageOpen", true)
            tryCompare(loader, "status", Loader.Ready)
            const accounts = loader.item
            tryVerify(() => !!accounts.panelContent && accounts.panelContent.activeFocus)
            accounts.usage.applyDaemonRecords(examples.records())
            accounts.usage.defaultAgent = "codex"
            tryVerify(() => accounts.providers.length === 6)
            keyClick(Qt.Key_2)
            tryVerify(() => findChild(accounts.panelContent, "agents.providerLaunch.1")?.picked)
            checkGreenRim(stage.capture(this, "window-agents-" + data.tag))
            keyClick(Qt.Key_Escape)
            tryCompare(stage.app, "usageOpen", false)
            tryCompare(loader, "active", false)
            compare(stage.panel.managerView, previous)
        }

        function test_homeChangesAgentOnlyInsideProject() {
            const panel = stage.panel
            panel.setAgent("build")
            compare(panel.currentAgent, "plan")
            verify(panel.errorText.includes("/workspace"))
            panel.workspaceDirectory = "/fixture/project"
            panel.setAgent("build")
            compare(panel.currentAgent, "build")
            compare(panel.errorText, "")
            panel.workspaceDirectory = Quickshell.env("HOME")
            compare(panel.currentAgent, "plan")
        }

        function test_remoteHomeRefusesWithoutLosingDraft() {
            const panel = stage.panel
            panel.currentDeviceId = "remote"
            panel.setInputText("Unsent draft")
            panel.sendFromInput()
            verify(panel.errorText.includes("/workspace"))
            compare(panel.panelContent.input.text, "Unsent draft")
            compare(panel.messageModel.count, 0)
        }

        function test_promptsFollowActiveSession() {
            const panel = stage.panel
            const prompt = panel.panelContent.actionPrompt
            panel.sessionId = "session-a"
            panel.addPendingPermission({ id: "p", sessionID: "session-b", action: "read" })
            compare(prompt.open, false)
            panel.addPendingPermission({ id: "p", sessionID: "session-a", action: "read" })
            compare(prompt.open, true)
            compare(prompt.permission.id, "p")
            const question = {
                id: "q", sessionID: "session-a", title: "Test type",
                fields: [{ key: "kind", type: "string", required: true, title: "Kind" }]
            }
            panel.addPendingForm(question)
            compare(prompt.form.id, "q")
            compare(prompt.permission, null)
            compare(panel.validateFormAnswer(question, {}).ok, false)
            compare(panel.validateFormAnswer(question, { kind: "smoke" }).ok, true)
            panel.removePendingForm("q")
            compare(prompt.permission.id, "p")
            panel.removePendingPermission("p", "session-a")
            compare(prompt.open, false)
        }

        function test_keyboardHistoryRestoresDraft() {
            const panel = stage.panel
            const input = panel.panelContent.input
            panel.promptHistory = ["Earlier prompt"]
            panel.setInputText("Unsent draft")
            input.forceActiveFocus()
            tryCompare(input, "activeFocus", true)
            keyClick(Qt.Key_Up)
            compare(input.text, "Earlier prompt")
            keyClick(Qt.Key_Down)
            compare(input.text, "Unsent draft")
            compare(panel.messageModel.count, 0)
        }

        function test_paletteShortcut() {
            const panel = stage.panel
            panel.panelContent.input.forceActiveFocus()
            keyClick(Qt.Key_P, Qt.ControlModifier | Qt.ShiftModifier)
            tryCompare(panel, "paletteOpen", true)
            tryVerify(() => panel.panelContent.palette.items.length > 0)
            keyClick(Qt.Key_Escape)
            tryCompare(panel, "paletteOpen", false)
        }

        function test_terminalLaunchIsIntercepted() {
            const panel = stage.panel
            Quickshell.commands = []
            panel.openYylvaTerminal()
            compare(Quickshell.commands, [["yylva", "terminal"]])
        }
    }
}
