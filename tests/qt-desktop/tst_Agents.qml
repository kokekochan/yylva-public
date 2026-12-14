import QtQuick
import QtTest
import Quickshell
import Quickshell.Io
import "plugins/yylva/agents" as Agents

// Use only the in-memory shell, even when a real Quickshell is installed.
Item {
    id: stage
    width: 1080
    height: 760
    readonly property var panel: plugin.item

    AgentExamples { id: examples }
    FileView { id: fileProbe; printErrors: false }
    Process { id: processProbe }
    Loader {
        id: plugin
        active: false
        sourceComponent: Agents.Panel {}
    }
    Item { id: host; anchors.fill: parent }
    SignalSpy { id: closed; target: stage.panel; signalName: "closeRequested" }
    SignalSpy { id: chooseModel; target: stage.panel; signalName: "chooseModelRequested" }
    SignalSpy { id: chat; target: stage.panel; signalName: "chatRequested" }

    TestCase {
        name: "Agents"
        when: windowShown

        function init() {
            verify(Quickshell.testHost && fileProbe.inMemory && processProbe.inMemory)
            stage.width = 1080
            plugin.active = true
            compare(plugin.status, Loader.Ready)
            panel.usage.applyDaemonRecords(examples.records())
            panel.attachContent(host)
            tryVerify(() => !!panel.panelContent && panel.panelContent.parent === host)
            tryVerify(() => panel.panelContent.activeFocus)
            panel.usage.defaultAgent = "codex"
            compare(panel.providers.length, 6)
            closed.clear()
            chat.clear()
            Quickshell.commands = []
        }

        function cleanup() {
            plugin.active = false
            Quickshell.commands = []
            Quickshell.overrides = ({})
        }

        function item(name) {
            const found = findChild(host, name)
            verify(!!found, "Missing " + name)
            return found
        }

        function palette(query, captureList) {
            keyClick(Qt.Key_K, Qt.ControlModifier)
            const search = item("agentCommandFilter")
            verify(panel.panelContent.commandsOpen)
            verify(search.activeFocus)
            if (captureList) {
                search.text = "claude"
                capture("actions")
            }
            search.text = query
            tryCompare(item("agentCommandList"), "count", 1)
        }

        function capture(name) {
            // The host is a plain Item. update() on an item without its own
            // paint node may never schedule a frame after the layout settles.
            verify(waitForPolish(host.Window.window))
            host.Window.window.update()
            verify(waitForRendering(host), "No Agents frame for " + name)
            const shot = grabImage(host)
            compare(shot.width, host.width)
            compare(shot.height, host.height)
            compare(shot.pixel(0, 0).toString(), "#111314")
            shot.save("agents-" + name + ".png")
        }

        function test_advicePickerRequiresAnExplicitEmbeddedRequest() {
            chooseModel.clear()
            keyClick(Qt.Key_Y, Qt.AltModifier)
            const job = panel.advisor.active
            verify(job.inMemory)
            job.stdout.text = JSON.stringify(examples.advice())
            job.stdout.streamFinished()
            job.exited(0)
            const compareModels = item("agents.adviceCompare.0")
            verify(!compareModels.visible)
            panel.nav.activate({ kind: "adviceCompare", index: 0 })
            compare(chooseModel.count, 0)
            panel.embedded = true
            verify(compareModels.visible)
            verify(waitForPolish(host.Window.window))
            mouseClick(compareModels)
            compare(chooseModel.count, 1)
            panel.nav.pointAt("adviceCompare")
            keyClick(Qt.Key_Return)
            compare(chooseModel.count, 2)
            keyClick(Qt.Key_Y, Qt.AltModifier)
            verify(!compareModels.visible)
            compare(Quickshell.commands.length, 0)
        }

        function test_staleAccountRowsAndPartialWindows() {
            panel.usage.applyDaemonRecords([{
                id: "codex", stale: true, fetchedAt: panel.nowMs - 7500000,
                accounts: [
                    { id: "first", active: true, limits: [{ label: "Daily", percent: 0.97 }] },
                    { id: "second", active: false, limits: [
                        { label: "Cap", limit: 50, used: null, unit: "calls" },
                        { label: "Used", limit: 50, used: 21, unit: "calls", percent: 42 }
                    ] }
                ]
            }])
            compare(panel.providers.length, 2)
            verify(!panel.alarming)
            for (let i = 0; i < 2; ++i) {
                verify(item("agentReportAge." + i).text.includes("2h 5m ago"))
                verify(item("usageLimit." + i + ".0").Accessible.description.includes("Saved report"))
            }
            const cap = item("usageLimit.1.0")
            verify(cap.visible)
            compare(cap.amount, "Limit 50 calls")
            compare(cap.reading, "")
            verify(!findChild(cap, "usageRing").visible)
            compare(item("usageLimit.1.1").reading, "42% used")
        }

        function test_greenAndResponsiveLayout() {
            compare(panel.accent.toString(), "#5eea8c")
            compare(panel.surface.toString(), "#111314")
            compare(panel.raised.toString(), "#191b1c")
            compare(panel.track.toString(), "#38423e")
            const popup = findChild(panel, "agentsPopup")
            const tray = findChild(panel, "agentsButton")
            const run = item("agents.providerLaunch.1")
            const remove = item("agents.providerRemove.1")
            const actions = item("agentActions.1")
            compare(run.Accessible.name, "Launch Claude Studio")
            keyClick(Qt.Key_2)
            verify(run.picked)
            compare(run.background.border.width, 2)
            verify(panel.alarming)
            capture("wide")
            for (const width of [1080, 420, 1080]) {
                stage.width = width
                tryCompare(panel.panelContent, "width", width)
                tryVerify(() => actions.width > 0 && run.x > remove.x && run.y === remove.y)
                verify(actions.width <= panel.column.width)
                verify(run.x + run.width <= actions.width + 1)
                compare(item("agentProvider.1").wide, width > 800)
                if (width === 420) capture("narrow")
            }
            panel.themeMode = "system"
            compare(panel.accent.toString(), "#cb1823")
            compare(popup.borderSpec.color.toString(), "#cb1823")
            compare(popup.borderSpec.widths.top, 2)
            compare(tray.item.color.toString(), "#cb1823")
            compare(tray.activeColor.toString(), "#cb1823")
        }

        function test_keyboardAndHostCommands() {
            keyClick(Qt.Key_Tab)
            verify(panel.nav.hasKey("chat"))
            keyClick(Qt.Key_Tab)
            verify(panel.nav.hasKey("terminal"))
            keyClick(Qt.Key_Down)
            verify(panel.nav.hasKey("providerLaunch", 0))
            keyClick(Qt.Key_J)
            verify(panel.nav.hasKey("providerLaunch", 1))
            keyClick(Qt.Key_C, Qt.AltModifier)
            compare(chat.count, 1)
            compare(closed.count, 0)
            palette("yylva terminal")
            keyClick(Qt.Key_Return)
            compare(Quickshell.commands, [["yylva", "terminal"]])
            compare(closed.count, 1)
            keyClick(Qt.Key_Escape)
            compare(closed.count, 2)
            keyClick(Qt.Key_4)
            compare(panel.actions.harnessFor(panel.providers[3]), "agy")
            compare(panel.actions.desktopFor(panel.providers[3]), null)
            verify(!panel.nav.commands().some(command => /antigravity/i.test(command.label)))
            keyClick(Qt.Key_O, Qt.AltModifier)
            compare(Quickshell.commands[1], ["omarchy-agent", "--agent", "opencode"])
        }

        function test_keyboardStarterAndFallbacks() {
            keyClick(Qt.Key_2)
            keyClick(Qt.Key_M, Qt.AltModifier)
            tryVerify(() => panel.nav.hasKey("make:theme", 1))
            keyClick(Qt.Key_Escape)
            compare(panel.actions.makesOpenIndex, -1)
            verify(panel.nav.hasKey("providerLaunch", 1))
            palette("create theme with claude studio")
            keyClick(Qt.Key_Return)
            compare(Quickshell.commands[0], ["omarchy-agent-make", "--agent", "claude", "theme"])
            panel.usage.applyDaemonRecords([])
            verify(panel.blankSlate)
            verify(panel.picking)
            panel.accounts.region = "cn"
            compare(panel.accounts.addGroup("subscription").map(p => p.providerId), ["minimax", "zai", "kimi"])
            compare(panel.accounts.addGroup("provider").map(p => p.providerId), ["deepseek"])
            verify(!panel.accounts.canChoose({ providerId: "deepseek" }))
        }

        function test_localModelCommands() {
            // A status update can lag the Update button. A second keyboard
            // invocation during that interval must not launch another job.
            const service = {
                localModel: { models: {
                    demo: { recipe: "demo", name: "Demo", kind: "text", unit: "active",
                        sub_state: "running", update: {} }
                } },
                networkModels: {
                    "peer/remote": { recipe: "remote", name: "Remote", host: "peer", kind: "text",
                        unit: "active", paired: true },
                    "peer/offline": { recipe: "offline", name: "Offline", host: "peer", kind: "text",
                        unit: "active", paired: true, offline: "yes" }
                },
                canShare: true, localRecipes: [], memoryFreeGib: -1,
                setupRows() { return [] },
                readFreeMemory() {},
                refreshLocal() {},
                refreshNetwork() {}
            }
            panel.bar = { shell: { firstPartyServiceFor(name) { return service } } }
            tryCompare(panel.providerSections, "count", 7)
            keyClick(Qt.Key_7)
            keyClick(Qt.Key_U, Qt.AltModifier)
            keyClick(Qt.Key_U, Qt.AltModifier)
            compare(Quickshell.commands, [["omarchy-models", "update", "--detach", "demo"]])
            keyClick(Qt.Key_A, Qt.AltModifier)
            compare(panel.models.networkOfferCount, 1)
            compare(panel.models.ownModelOffers[0].target, "peer/remote")
            verify(item("agents.ownModel.0").visible)
        }

        function test_terminalTrayShortcut() {
            const tray = findChild(panel, "agentsButton")
            tray.pressed(Qt.RightButton)
            compare(Quickshell.commands, [["yylva", "terminal"]])
            Quickshell.overrides = ({ YYLVA_PROFILE: "development" })
            tray.pressed(Qt.RightButton)
            compare(Quickshell.commands[1], ["yylva-dev", "terminal"])
        }

        function test_paletteTracksAccountAfterReorder() {
            palette("launch claude personal", true)
            panel.usage.moveProvider("claude/two", 0)
            tryCompare(panel.providers[0].account, "id", "two")
            keyClick(Qt.Key_Return)
            verify(!panel.panelContent.commandsOpen)
            compare(Quickshell.commands.length, 1)
            compare(Quickshell.commands[0].slice(3), ["run-line", "claude", "two", "omarchy-agent", "--agent", "claude"])
        }

        function test_paletteAndConfirmationRejectReplacedAccount() {
            palette("launch claude studio")
            const refreshed = examples.records()
            refreshed[1].accounts[0].id = "replacement"
            panel.usage.applyDaemonRecords(refreshed)
            keyClick(Qt.Key_Return)
            compare(Quickshell.commands.length, 0)
            verify(panel.panelContent.commandsOpen)
            keyClick(Qt.Key_Escape)
            verify(panel.panelContent.activeFocus)
            keyClick(Qt.Key_2)
            keyClick(Qt.Key_Delete)
            const confirmation = item("agentsConfirmation")
            verify(confirmation.opened)
            compare(confirmation.target.account.id, "replacement")
            panel.usage.applyDaemonRecords(examples.records())
            confirmation.confirmed()
            compare(Quickshell.commands.length, 0)
            verify(!confirmation.opened)
            keyClick(Qt.Key_2)
            keyClick(Qt.Key_X)
            verify(confirmation.opened)
            confirmation.canceled()
            compare(Quickshell.commands.length, 0)
        }

        function test_dragReorder() {
            const handle = item("agentHandle.1")
            const start = handle.mapToItem(host, handle.width / 2, handle.height / 2)
            const stop = item("agentHandle.0").mapToItem(host, handle.width / 2, handle.height / 2)
            mousePress(host, start.x, start.y, Qt.LeftButton)
            compare(panel.nav.dragIndex, 1)
            mouseMove(host, stop.x, stop.y)
            compare(panel.nav.dragTarget, 0)
            mouseRelease(host, stop.x, stop.y, Qt.LeftButton)
            tryCompare(panel.nav, "dragIndex", -1)
            compare(panel.usage.providerOrder[0], "claude/one")
        }

        function test_reorderAndRename() {
            keyClick(Qt.Key_2)
            keyClick(Qt.Key_Up, Qt.ControlModifier)
            tryVerify(() => panel.nav.hasKey("providerLaunch", 0))
            compare(panel.usage.providerOrder[0], "claude/one")
            compare(panel.providers[0].account.id, "one")
            keyClick(Qt.Key_F2)
            const field = item("agentRename.0")
            tryVerify(() => field.activeFocus)
            keyClick(Qt.Key_X)
            compare(panel.actions.deleteTarget, null)
            field.text = "Private office"
            keyClick(Qt.Key_Return)
            verify(!panel.renaming)
            compare(Quickshell.commands[0], ["omarchy-agent-account-rename", "claude", "one", "Private office"])
            keyClick(Qt.Key_F2)
            keyClick(Qt.Key_Escape)
            compare(Quickshell.commands.length, 1)
        }

        function test_addAndBack() {
            stage.width = 420
            keyClick(Qt.Key_A, Qt.AltModifier)
            verify(panel.picking)
            compare(panel.accounts.addColumns, 2)
            panel.accounts.addChecks = ({ claude: "additional" })
            tryVerify(() => panel.nav.hasKey("choice", "claude"))
            keyClick(Qt.Key_Return)
            compare(panel.accounts.addStage, "name")
            const name = item("newAgentAccount")
            tryVerify(() => name.activeFocus)
            keyClick(Qt.Key_R)
            verify(name.text.length === 1)
            keyClick(Qt.Key_Escape)
            verify(panel.indexShown)
            compare(closed.count, 0)
            keyClick(Qt.Key_A, Qt.AltModifier)
            panel.accounts.chooseAddProvider("more-providers")
            compare(panel.accounts.addStage, "more")
            keyClick(Qt.Key_Escape)
            compare(panel.accounts.addStage, "pick")
            keyClick(Qt.Key_Escape)
            verify(panel.indexShown)
        }

        function test_loginInputIsPrivateAndCleared() {
            const accounts = panel.accounts
            accounts.beginAdd("agy", false, false, ["fixture-only"])
            accounts.handleAddLine("@@omarchy status Ready")
            accounts.handleAddLine("@@omarchy paste Finish sign-in")
            const code = item("agentCode")
            tryVerify(() => code.activeFocus)
            compare(code.echoMode, TextInput.Password)
            code.text = "fixture"
            verify(code.displayText !== code.text)
            keyClick(Qt.Key_Return)
            compare(code.text, "")
            verify(!code.visible)
            verify(accounts.addCheckingCode)
            accounts.handleAddLine("@@omarchy done Complete")
            verify(panel.indexShown)
            compare(accounts.addPasteHint, "")
            accounts.handleAddLine("@@omarchy error Late answer")
            verify(panel.indexShown)
        }
    }
}
