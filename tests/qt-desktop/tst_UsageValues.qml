import QtQuick
import QtTest

DesktopStage {
    id: stage

    TestCase {
        name: "UsageValues"
        when: windowShown
        property var panel

        function initTestCase() {
            stage.start(this)
            stage.app.width = 420
            stage.app.usageOpen = true
            const loader = findChild(stage.app, "usageLoader")
            tryCompare(loader, "ready", true)
            panel = loader.item
        }

        function show(record) {
            panel.usage.applyDaemonRecords([Object.assign({ id: "codex", tierLabel: "Pro" }, record)])
            verify(waitForPolish(stage.app.Window.window))
            return findChild(stage.app, "agentSpend.0")
        }

        function test_missingAmountsAreNotZero_data() {
            return [null, "", "  ", false, true, "NaN", "0x12", -3, [0], {}]
                .map((value, i) => ({ tag: "invalid-" + i, value: value }))
        }

        function test_missingAmountsAreNotZero(data) {
            const ledger = show({
                spend: { amount: data.value, cap: 20 },
                balance: { remaining: data.value, funded: 50 }
            })
            verify(!ledger.visible)
            verify(!findChild(stage.app, "agentBalance.0").visible)
            verify(!panel.alarming)
            compare(panel.format.formatMoney(data.value, "USD"), "")
        }

        function test_confirmedZeroAndSmallCosts() {
            const ledger = show({
                spend: { amount: "0", currency: "USD" },
                balance: { remaining: 0, funded: 20, currency: "EUR" }
            })
            verify(ledger.visible)
            compare(ledger.amount, "$0.00")
            compare(findChild(stage.app, "agentBalance.0").amount, "€0.00 / €20.00 left")
            verify(panel.alarming)
            compare(panel.format.formatMoney("0.001", "USD"), "<$0.01")
            compare(panel.format.formatMoney(3.5, ""), "3.50")
        }

        function test_undatedSeriesRetainsOnlyTheReportedTotal() {
            for (const through of [null, "", "invalid", "2026-02-29", "2026-13-01"]) {
                const ledger = show({ spend: { amount: 5, days: [2, 3], through: through, currency: "USD" } })
                compare(ledger.amount, "$5.00")
                compare(ledger.spend.days.length, 0)
                verify(!findChild(ledger, "agentSpendBar.0"))
                compare(panel.format.spendDayText(ledger.spend, [], 0), "")
            }
        }

        function test_datedSeriesKeepsGapsAndActualZeros() {
            const ledger = show({
                spend: { amount: 5, days: [2, null, "", false, "bad", -2, 0, 3], through: "2026-03-08", currency: "USD" }
            })
            const first = findChild(ledger, "agentSpendBar.0")
            const zero = findChild(ledger, "agentSpendBar.6")
            const last = findChild(ledger, "agentSpendBar.7")
            verify(first.visible && first.width > 0 && last.height > first.height)
            const label = i => panel.format.spendDayText(ledger.spend, [], i)
            compare(label(0), "1 Mar · $2.00")
            for (let i = 1; i < 6; ++i) {
                compare(findChild(ledger, "agentSpendBar." + i).opacity, 0)
                compare(label(i), "")
            }
            verify(zero.x >= first.width * 6)
            compare(zero.opacity, 1)
            compare(label(6), "7 Mar · $0.00")
            compare(label(7), "8 Mar · $3.00")
        }

        function test_localLedgerUsesOnlyMatchingLocalDays() {
            const days = [{ date: "2026-12-13", totalTokens: 480, messageCount: 2 }]
            const raw = { amount: 2, days: [1, 1], currency: "GBP" }
            const local = show({ spend: raw, recentDays: days })
            compare(panel.format.spendDayText(local.spend, days, 1), "13 Dec · £1.00 · 480 tokens")
            compare(panel.format.spendDayText(local.spend, days, 0), "12 Dec · £1.00")
            raw.utc = true
            const undated = show({ spend: raw, recentDays: days })
            compare(undated.spend.days.length, 0)
            raw.through = days[0].date
            const utc = show({ spend: raw, recentDays: days })
            compare(panel.format.spendDayText(utc.spend, days, 1), "13 Dec · £1.00")
        }

        function test_headlineUsesAccountTotalsOnceAndAddsDeviceCounters() {
            const date = Qt.formatDate(new Date(panel.nowMs), "yyyy-MM-dd")
            const reports = [
                { id: "codex", source: "work", scope: "account", todayTotalTokens: 42, todayPrompts: 3,
                    recentDays: [{ date: date, totalTokens: 180, messageCount: 1 }] },
                { id: "codex", source: "home", scope: "account", todayTotalTokens: 40, todayPrompts: 3,
                    recentDays: [{ date: date, totalTokens: 170 }] },
                { id: "codex", source: "machine", scope: "device", todayTotalTokens: 80 },
                { id: "claude", source: "one", scope: "device", todayTotalTokens: 10, todayPrompts: 2 },
                { id: "claude", source: "two", scope: "device", todayTotalTokens: 15,
                    recentDays: [{ date: date, messageCount: 40 }] },
                { id: "claude", source: "old", scope: "device", todayTotalTokens: 100, stale: true },
                { id: "claude", source: "past", scope: "device", todayTotalTokens: 130,
                    fetchedAt: panel.nowMs - 864000000, recentDays: [{ date: "2000-01-01", totalTokens: 120 }] }
            ]
            for (const order of [reports, reports.slice().reverse()]) {
                panel.usage.applyDaemonRecords(order)
                const phrases = panel.summary.summaryPhrases
                verify(phrases.includes("tokensToday 67"))
                verify(phrases.includes("tokensThisWeek 220"))
                verify(phrases.includes("promptsToday 5"))
            }
        }
    }
}
