import QtQuick
import QtTest
import "../../apps/agents/UsageLimits.js" as Limits
import "../../apps/agents/UsageProjection.js" as Records

TestCase {
    name: "UsageLimits"

    function test_fractionCountsAndUncapped() {
        const rows = Limits.windows({ limits: [
            { label: "Session", percent: 0.42 },
            { label: "Remote", percent: 42 },
            { label: "Jobs", used: 2, limit: 3, unit: "jobs" },
            { label: "Long window", used: 115, limit: 100, percent: 1.15, unit: "requests" },
            { label: "Uncapped", used: 12, limit: 0, unit: "messages" },
            { label: "Known zero", percent: 0 },
            { label: "Unknown", percent: null },
            { label: "Malformed", percent: "invalid" },
            null
        ] })
        compare(rows.length, 6)
        compare(rows[0].percent, rows[1].percent)
        compare(Limits.percentText(rows[2].percent), "66.7%")
        compare(Limits.amountText(rows[2]), "2 / 3 jobs")
        compare(Limits.percentText(rows[3].percent), "115%")
        compare(Limits.amountText(rows[3]), "115 / 100 requests")
        compare(rows[4].percent, -1)
        compare(Limits.percentText(rows[4].percent), "")
        compare(Limits.amountText(rows[4]), "12 messages")
        compare(Limits.percentText(rows[5].percent), "0%")
        compare(Limits.percentText(0.0001), "<0.1%")
        compare(Limits.percentText(0.9999), ">99.9%")
    }

    function test_timesAndModelLimits() {
        const now = 1700000000000
        compare(Limits.timestampMs(now), now)
        compare(Limits.timestampMs(now / 1000), now)
        compare(Limits.timestampMs(new Date(now).toISOString()), now)
        compare(Limits.timestampMs("invalid"), 0)
        compare(Limits.timestampMs(null), 0)
        const record = { limits: [
            { label: "30m window", percent: 0.25 },
            { label: "5h window", percent: 0.42 },
            { label: "Weekly", percent: 0.18 },
            { title: "Model B Weekly", percent: 0.95 },
            { label: "Monthly", percent: 0.98, resetsAt: now - 1 }
        ] }
        const rows = Limits.windows(record)
        compare(rows.map(row => row.title), ["30m window", "5h window", "Weekly", "Model B Weekly", "Monthly"])
        compare(rows[4].percent, 0.98)
        compare(Limits.bindingWindow(record, now).title, "5h window")
    }

    function test_oneAccountRetainsAllNonduplicateWindows() {
        const report = Records.displayProvider({
            id: "codex", stale: true, fetchedAt: 1700000000,
            limits: [{ label: "Session", percent: 0.3 }, { label: "Weekly", percent: 0.7 }],
            accounts: [{ id: "work", label: "Office", active: true,
                limits: [{ label: "Session", percent: 0.3 }, { title: "Model B Weekly", percent: 0.1 }] }]
        })
        const rows = Records.accountLines([report])
        compare(rows.length, 1)
        compare(rows[0].reportLabel, "Office")
        compare(rows[0].limitsStale, true)
        compare(rows[0].limitsFetchedAt, 1700000000000)
        compare(Limits.windows(rows[0]).map(w => w.title), ["Session", "Model B Weekly", "Weekly"])
    }

    function test_accountLimitsAndSpendingDoNotCrossRows() {
        const report = Records.displayProvider({
            id: "claude", accountId: "work",
            limits: [{ label: "Session", percent: 0.9 }],
            spend: { amount: 25, cap: 100 },
            balance: { remaining: 25 },
            accounts: [
                { id: "home", limits: [{ label: "Weekly", percent: 0.3 }] },
                { id: "work", limits: [{ label: "Weekly", percent: 0.5 }] }
            ]
        })
        const rows = Records.accountLines([report])
        compare(rows.length, 2)
        compare(rows[0].limits.length, 1)
        compare(rows[0].spend, null)
        compare(rows[0].balance, null)
        compare(rows[1].limits.length, 2)
        compare(rows[1].spend.amount, 25)
        compare(rows[1].balance.remaining, 25)
    }

    function test_sameProviderAcrossSourcesHasStableIdentity() {
        const reports = ["first", "second"].map(source => Records.displayProvider({
            id: "codex", source: source, accountId: "work", tierLabel: "Pro"
        }))
        const rows = Records.accountLines(reports)
        verify(rows[0].reportLabel !== rows[1].reportLabel)
        verify(Records.lineId(rows[0]) !== Records.lineId(rows[1]))
        const reversed = Records.accountLines(reports.reverse())
        compare(Records.lineId(rows[0]), Records.lineId(reversed[1]))
    }
}
