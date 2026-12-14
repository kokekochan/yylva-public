import QtQuick
import QtTest

DesktopStage {
    id: stage

    TestCase {
        name: "UsageRecovery"
        when: windowShown
        property var loader

        function initTestCase() {
            stage.start(this)
            loader = findChild(stage.app, "usageLoader")
        }

        function init() {
            stage.app.width = 420
            stage.app.usageOpen = true
            tryCompare(loader, "ready", true)
            tryVerify(() => loader.item.panelContent.activeFocus)
        }

        function cleanup() {
            stage.app.usageOpen = false
        }

        function test_emptyReportsOfferSetupAndRecovery() {
            const panel = loader.item
            panel.usage.applyDaemonRecords([])
            const notice = findChild(stage.app, "agentReportNotice")
            verify(notice.visible)
            verify(notice.text.includes("usage sources"))
            verify(notice.text.includes("refresh"))
            verify(findChild(stage.app, "agentAccountPicker").visible)
            panel.usage.externalProblem = "Collector unavailable."
            verify(notice.text.includes("retry"))
            panel.usage.applyDaemonRecords([{ id: "codex", tierLabel: "Pro", ready: true }])
            verify(notice.text.includes("saved reports"))
            panel.usage.externalProblem = ""
            verify(!notice.visible)
            keyClick(Qt.Key_R)
            verify(panel.usage.refreshing)
            compare(findChild(stage.app, "agents.refresh.0").text, "Refreshing…")
        }

        function test_allWindows_data() {
            return [ { tag: "wide", width: 1080 }, { tag: "narrow", width: 360 } ]
        }

        function test_allWindows(data) {
            stage.app.width = data.width
            const panel = loader.item
            const now = panel.nowMs
            panel.usage.applyDaemonRecords([{
                id: "codex", name: "Codex", ready: true, source: "workstation",
                limits: [
                    { label: "5h window", used: 82, limit: 200, percent: 0.41, unit: "requests",
                        resetsAt: now + 9210000 },
                    { label: "Weekly", percent: 0.58, resetsAt: now + 299200000 },
                    { label: "Build reviews", used: 12, limit: 10, unit: "reviews",
                        percent: 1.2, resetsAt: now - 1000 },
                    { label: "Local tokens", used: 813, limit: 0, unit: "tokens" }
                ],
                accounts: [{ id: "office", label: "Studio", active: true, plan: "Pro",
                    limits: [{ title: "Model B Weekly", percent: 0.38 }] }],
                balance: { currency: "USD", remaining: 42, funded: 80 },
                spend: { currency: "USD", cap: 100, amount: 48, estimated: true }
            }])
            tryVerify(() => !!findChild(stage.app, "usageLimit.0.4"))
            verify(waitForPolish(stage.app.Window.window))
            const section = findChild(stage.app, "agentProvider.0")
            compare(section.windows.length, 5)
            const rows = []
            for (let i = 0; i < section.windows.length; ++i) {
                const quota = findChild(stage.app, "usageLimit.0." + i)
                verify(quota.visible)
                verify(quota.height > 0 && quota.width > 0)
                verify(quota.Accessible.name.length > 0 && quota.Accessible.description.length > 0)
                const position = quota.mapToItem(section, 0, 0)
                verify(position.x >= 0 && position.x + quota.width <= section.width + 1)
                verify(position.y >= 0 && position.y + quota.height <= section.height + 1)
                rows.push(quota)
            }
            compare(rows[0].title, "Model B Weekly")
            compare(rows[1].reading, "41% used")
            verify(rows[1].detail.includes("82 / 200 requests"))
            verify(rows[1].detail.includes("2h 33m"))
            verify(rows[2].detail.includes("3d 11h"))
            compare(rows[3].reading, "120% used")
            compare(findChild(rows[3], "usageRing").sweep, 360)
            verify(rows[3].detail.includes("Past reset"))
            verify(!panel.alarming)
            compare(rows[4].amount, "813 tokens")
            verify(!findChild(rows[4], "usageRing").visible)
            const balance = findChild(stage.app, "agentBalance.0")
            const spend = findChild(stage.app, "agentSpend.0")
            verify(balance.visible && balance.amount.includes("$42.00 / $80.00"))
            verify(spend.visible && spend.amount.includes("$48.00 of $100.00"))
        }

        function test_staleReportShowsTimeAndDoesNotInventFreeQuota() {
            const panel = loader.item
            panel.usage.applyDaemonRecords([{
                id: "codex", name: "Codex", stale: true, fetchedAt: panel.nowMs - 7500000,
                limits: [{ label: "Session", percent: 0.72, resetsAt: panel.nowMs - 5000 }]
            }])
            const label = findChild(stage.app, "agentReportAge.0")
            verify(label.visible && label.text.includes("2h 5m ago"))
            const quota = findChild(stage.app, "usageLimit.0.0")
            compare(quota.reading, "72% used")
            verify(quota.Accessible.description.includes("Saved report"))
        }

        function test_missingModuleCanRetryAndGoBack() {
            const missing = Qt.createComponent(Qt.resolvedUrl("missing-agent-panel.qml"))
            compare(missing.status, Component.Error)
            loader.definition = missing
            tryCompare(loader, "failed", true)
            const reason = findChild(stage.app, "usageLoadProblem")
            verify(reason.visible)
            verify(reason.text.includes("missing"))
            verify(reason.text.includes("usage list"))
            verify(!reason.text.includes("file:"))
            const retry = findChild(stage.app, "usageRetry")
            tryCompare(retry, "activeFocus", true)
            keyClick(Qt.Key_R)
            tryCompare(loader, "ready", true)
            verify(!retry.visible)
            loader.definition = missing
            tryCompare(loader, "failed", true)
            mouseClick(retry)
            tryCompare(loader, "ready", true)
            loader.definition = missing
            keyClick(Qt.Key_Escape)
            tryCompare(stage.app, "usageOpen", false)
        }
    }
}
