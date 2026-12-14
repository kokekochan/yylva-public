import QtQuick
import QtTest
import Quickshell

DesktopStage {
    id: stage
    AgentExamples { id: examples }

    TestCase {
        name: "UsageAdvisor"
        when: windowShown
        property var loader
        readonly property var agents: loader ? loader.item : null
        readonly property var advisor: agents ? agents.advisor : null

        function initTestCase() {
            stage.start(this)
            loader = findChild(stage.app, "usageLoader")
        }

        function init() {
            stage.app.width = 1080
            stage.app.height = 800
            stage.app.usageOpen = true
            tryCompare(loader, "ready", true)
            tryVerify(() => agents.panelContent.activeFocus)
            agents.usage.applyDaemonRecords(examples.records())
            verify(!advisor.expanded && !advisor.busy)
            verify(waitForPolish(stage.app.Window.window))
            Quickshell.commands = []
        }

        function cleanup() {
            stage.panel.paletteOpen = false
            stage.panel.clearInput()
            stage.panel.currentDeviceId = "local"
            stage.app.usageOpen = false
            Quickshell.overrides = ({})
            Quickshell.commands = []
        }

        function item(name) {
            const found = findChild(stage.app, name)
            verify(!!found, "Missing " + name)
            return found
        }

        function currentJob() {
            const job = advisor.active
            verify(advisor.busy && job.inMemory && job.running)
            compare(job.command, [agents.executable, "usage", "advise", "--json"])
            verify(!item("agents.adviceRefresh.0").enabled)
            return job
        }

        function finish(data, exitFirst = false) {
            const job = currentJob()
            if (exitFirst) job.exited(0)
            job.stdout.text = JSON.stringify(data) + "\n"
            job.stdout.streamFinished()
            if (!exitFirst) {
                verify(advisor.busy && advisor.report === null)
                job.exited(0)
            }
            verify(!advisor.busy && advisor.report !== null)
            compare(advisor.problem, "")
            compare(item("usageAdviceSummary").Accessible.name, data.summary)
        }

        function test_report_data() {
            return stage.sizes.concat([{ tag: "compact", width: 360 }])
        }

        function test_report(data) {
            stage.app.width = data.width
            const model = stage.panel.currentModelKey
            const analyze = item("agents.advice.0")
            compare(analyze.Accessible.name, "Analyze usage with local rules")
            compare(analyze.Accessible.description, "Alt+Y")
            verify(!item("usageAdviceReport").visible)
            verify(waitForPolish(stage.app.Window.window))
            mouseClick(analyze)
            verify(item("usageAdviceReport").visible)
            const job = currentJob()
            agents.nav.activate({ kind: "adviceRefresh" })
            compare(advisor.active, job)
            const dataSet = examples.advice()
            finish(dataSet)
            verify(waitForPolish(stage.app.Window.window))
            const report = item("usageAdviceReport")
            verify(report.height > 100 && report.width <= agents.panelFlick.width)
            verify(item("agentProvider.0").y >= report.y + report.height)
            compare(item("usageAdviceLimits").Accessible.name, dataSet.limitations.join(" "))
            for (let i = 0; i < dataSet.recommendations.length; ++i) {
                const evidence = item("usageEvidence." + i)
                const action = item("usageAction." + i)
                compare(evidence.Accessible.name, dataSet.recommendations[i].evidence)
                compare(action.Accessible.name, dataSet.recommendations[i].action)
                for (const line of [evidence, action]) {
                    compare(line.textFormat, Text.PlainText)
                    const pos = line.mapToItem(report, 0, 0)
                    verify(pos.x >= 0 && pos.x + line.width <= report.width)
                    verify(pos.y >= 0 && pos.y + line.height <= report.height)
                    verify(!line.truncated && line.paintedWidth <= line.width + 1)
                }
            }
            verify(item("agents.adviceCompare.0").visible)
            stage.capture(this, "usage-advice-" + data.tag)
            if (data.width === 360) {
                keyClick(Qt.Key_PageDown)
                verify(agents.panelFlick.contentY > 0)
                keyClick(Qt.Key_PageUp)
                compare(agents.panelFlick.contentY, 0)
            }
            compare(stage.panel.currentModelKey, model)
            compare(Quickshell.commands.length, 0)
            keyClick(Qt.Key_Escape)
            verify(!advisor.expanded && advisor.report === null && stage.app.usageOpen)
            verify(agents.nav.hasKey("advice"))
            keyClick(Qt.Key_Escape)
            tryCompare(stage.app, "usageOpen", false)
        }

        function test_compareOpensChoicesWithoutChangingModel() {
            const panel = stage.panel
            const model = panel.currentModelKey
            panel.setInputText("Check the draft stays private")
            keyClick(Qt.Key_Y, Qt.AltModifier)
            finish(examples.advice())
            verify(waitForPolish(stage.app.Window.window))
            mouseClick(item("agents.adviceCompare.0"))
            tryCompare(stage.app, "usageOpen", false)
            compare(panel.managerView, "chat")
            tryCompare(panel, "paletteOpen", true)
            tryCompare(panel.panelContent.palette, "mode", "models")
            compare(panel.currentModelKey, model)
            compare(panel.panelContent.input.text, "Check the draft stays private")
            compare(Quickshell.commands.length, 0)
        }

        function test_draftIsLocalEditableAndUnsent() {
            const panel = stage.panel
            panel.setInputText("Existing private draft")
            keyClick(Qt.Key_Y, Qt.AltModifier)
            const data = examples.advice()
            data.unexpected = "private marker"
            data.recommendations[0].unknown = "private marker"
            finish(data)
            verify(!advisor.canDraft)
            panel.clearInput()
            panel.currentDeviceId = "remote"
            verify(!advisor.canDraft)
            panel.currentDeviceId = "local"
            tryCompare(advisor, "canDraft", true)
            verify(waitForPolish(stage.app.Window.window))
            mouseClick(item("agents.adviceDraft.0"))
            tryCompare(stage.app, "usageOpen", false)
            compare(panel.managerView, "chat")
            compare(panel.sessionId, "")
            verify(panel.scope.atHome)
            const draft = panel.panelContent.input.text
            verify(draft.includes("lighter model"))
            verify(draft.includes(data.recommendations[0].evidence))
            verify(!draft.includes("private marker"))
            compare(panel.messageModel.count, 0)
            compare(panel.promptQueue.length, 0)
            verify(!panel.busy)
            compare(Quickshell.commands.length, 0)
        }

        function test_keyboardRefreshAndPartialEvidence() {
            Quickshell.overrides = ({ YYLVA_PROFILE: "development" })
            keyClick(Qt.Key_R)
            verify(!advisor.busy && !advisor.expanded)
            keyClick(Qt.Key_Y, Qt.AltModifier)
            compare(currentJob().command[0], "yylva-dev")
            finish(examples.advice(), true)
            keyClick(Qt.Key_Down)
            verify(agents.nav.hasKey("adviceCompare"))
            keyClick(Qt.Key_Left)
            verify(agents.nav.hasKey("adviceRefresh"))
            keyClick(Qt.Key_Return)
            verify(!item("agents.adviceCompare.0").visible)
            const partial = examples.advice()
            partial.summary = "Reviewed 0 runs and 2 cached snapshots. 1 suggestion."
            partial.recommendations.shift()
            partial.limitations.unshift("Run history unavailable.")
            Object.assign(partial.counts, { runs: 0, completed_runs: 0, sessions: 0, candidates: 0 })
            finish(partial)
            verify(!item("agents.adviceCompare.0").visible)
            verify(item("usageAdviceLimits").text.includes("Run history unavailable."))
            compare(item("usageEvidence.0").text, partial.recommendations[0].evidence)
            keyClick(Qt.Key_Y, Qt.AltModifier)
            verify(!advisor.expanded)
        }

        function test_emptyReportInCommandPalette() {
            agents.usage.applyDaemonRecords([])
            keyClick(Qt.Key_K, Qt.ControlModifier)
            const filter = item("agentCommandFilter")
            tryCompare(filter, "activeFocus", true)
            filter.text = "analyze usage"
            tryCompare(item("agentCommandList"), "count", 1)
            keyClick(Qt.Key_Return)
            const data = examples.advice()
            data.summary = "No local evidence to assess yet."
            for (let key of Object.keys(data.counts)) data.counts[key] = 0
            data.recommendations = []
            data.limitations.splice(0, 1, "No run history yet.", "No usage snapshots cached.")
            finish(data)
            verify(item("usageAdviceLimits").text.includes("No run history yet."))
            verify(!item("agents.adviceCompare.0").visible)
            verify(item("agentAccountPicker").visible)
            verify(item("agentReportNotice").visible)
        }

        function test_longReportLeavesProvidersReachable() {
            stage.app.width = 360
            stage.app.height = 480
            const data = examples.advice()
            data.summary = "Reviewed 3 runs and 2 cached snapshots. 4 suggestions."
            Object.assign(data.counts, { runs: 3, completed_runs: 3, sessions: 5, candidates: 0,
                                         unknown_models: 2, retry_tasks: 1, model_buckets: 1 })
            data.recommendations.splice(0, 1, {
                kind: "local_command",
                title: "Use a command for repeated checks",
                evidence: "2 brief Plan results for Git status had no model label.",
                action: "Try git status --short directly for the next check."
            }, {
                kind: "retry",
                title: "Review repeated attempts",
                evidence: "1 task had multiple execution or verification attempts.",
                action: "Inspect failures and narrow the next task before retrying. Keep independent verification."
            })
            data.recommendations.push({
                kind: "context",
                title: "Check how much context carries over",
                evidence: "Claude reported 12000 input and 500 output tokens for Claude Opus. Separate cache counters are excluded.",
                action: "Try a fresh chat for unrelated requests. Keep context for deep analysis and compare similar tasks."
            })
            data.limitations.unshift("Missing model labels on 2 sessions. Role requests cannot confirm actual use.")
            keyClick(Qt.Key_Y, Qt.AltModifier)
            finish(data)
            verify(waitForPolish(stage.app.Window.window))
            verify(item("usageAdviceReport").height > agents.panelFlick.height)
            verify(!item("agents.adviceCompare.0").visible)
            compare(item("usageAction.3").text, data.recommendations[3].action)
            keyClick(Qt.Key_Down)
            verify(agents.nav.hasKey("adviceRefresh"))
            keyClick(Qt.Key_Down)
            verify(agents.nav.hasKey("providerLaunch", 0))
            const launch = item("agents.providerLaunch.0")
            const y = launch.mapToItem(agents.panelFlick, 0, 0).y
            verify(y >= 0 && y + launch.height <= agents.panelFlick.height)
        }

        function test_malformedOrFailedReport_data() {
            const unknown = examples.advice()
            unknown.recommendations[0].kind = "unknown"
            const badLine = examples.advice()
            badLine.recommendations[0].action = "secret\nerror"
            const badCount = examples.advice()
            badCount.counts.sessions = -1
            return [
                { tag: "stderr", code: 1, text: JSON.stringify(examples.advice()) },
                { tag: "malformed", code: 0, text: "{secret" },
                { tag: "bad-count", code: 0, text: JSON.stringify(badCount) },
                { tag: "bad-line", code: 0, text: JSON.stringify(badLine) },
                { tag: "unknown", code: 0, text: JSON.stringify(unknown) },
                { tag: "oversized", code: 0, text: " ".repeat(32768) + JSON.stringify(examples.advice()) }
            ]
        }

        function test_malformedOrFailedReport(data) {
            keyClick(Qt.Key_Y, Qt.AltModifier)
            const job = currentJob()
            job.stderr.text = "secret"
            job.stderr.streamFinished()
            job.stdout.text = data.text
            job.stdout.streamFinished()
            job.exited(data.code)
            verify(!advisor.busy && advisor.report === null)
            const message = item("usageAdviceSummary")
            compare(message.Accessible.role, Accessible.AlertMessage)
            verify(message.text.includes("retry") && !message.text.includes("secret"))
            verify(!item("agents.adviceCompare.0").visible)
            const retry = item("agents.adviceRefresh.0")
            compare(retry.text, "Retry")
            verify(waitForPolish(stage.app.Window.window))
            mouseClick(retry)
            finish(examples.advice())
        }

        function test_cancelTimeoutAndLateOutput() {
            keyClick(Qt.Key_Y, Qt.AltModifier)
            const obsolete = currentJob()
            // Reopen synchronously before Qt deletes the canceled worker.
            agents.nav.back()
            verify(!obsolete.running && !advisor.busy)
            agents.nav.activate({ kind: "advice" })
            const current = currentJob()
            obsolete.stdout.text = JSON.stringify(examples.advice())
            obsolete.stdout.streamFinished()
            obsolete.exited(0)
            compare(advisor.active, current)
            verify(advisor.report === null)
            const timeout = findChild(agents, "usageAdviceTimeout")
            verify(timeout.running)
            timeout.triggered()
            verify(!advisor.busy && !current.running && advisor.problem.includes("timed out"))
        }
    }
}
