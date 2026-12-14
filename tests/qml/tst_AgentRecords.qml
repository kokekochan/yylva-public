import QtQuick
import QtCore
import QtTest
import "../../apps/agents/UsagePaths.js" as Paths
import "../../apps/agents/UsageProjection.js" as Records
import "../../apps/agents/UsageSnapshots.js" as Snapshots
import "../../apps/agents/ReorderModel.js" as Reorder

TestCase {
  name: "AgentRecords"

  function test_userConfiguredPaths() {
    var state = Paths.localPath(StandardPaths.writableLocation(StandardPaths.GenericStateLocation))
    verify(state.startsWith("/"))
    compare(Paths.localPath("file:///tmp/one%20two%25"), "/tmp/one two%")
    compare(Paths.expand("", "/private"), "")
    compare(Paths.expand("~", "/private"), "/private")
    compare(Paths.expand("~/team", "/private"), "/private/team")
    compare(Paths.expand("$HOME/team", "/private"), "/private/team")
    compare(Paths.expand("team", "/private"), "/private/team")
    compare(Paths.expand("/other/team", "/private"), "/other/team")
    compare(Paths.expand("$HOME-other", "/private"), "/private/$HOME-other")
  }

  function test_accountIdentityAndStableOrder() {
    var rows = Records.accountLines([
      Records.displayProvider({ id: "codex", name: "Codex", accounts: [
        { id: "one", email: "one@example.invalid", label: "Work", limits: [{ percent: 0.9 }] },
        { id: "two", label: "Home", plan: "Pro" }
      ] }),
      Records.displayProvider({ id: "local", name: "Local" }),
      Records.displayProvider({ id: "claude", name: "Claude" })
    ])
    compare(rows.map(Records.lineId), ["codex/one@example.invalid", "codex/two", "local", "claude"])
    rows[0].account.label = "Renamed"
    compare(Records.lineId(rows[0]), "codex/one@example.invalid")
    compare(rows[0].limits[0].percent, 0.9)
    compare(rows[1].limits.length, 0)
    compare(rows[1].tierLabel, "Pro")
    var ordered = Records.orderedProviders(rows, ["codex/two", "local"])
    compare(ordered.map(Records.lineId), ["codex/two", "local", "codex/one@example.invalid", "claude"])
    compare(Records.lineId(rows[0]), "codex/one@example.invalid")
  }

  function test_snapshotsKeepPrivateFieldsLocal() {
    var source = {
      id: "codex", name: "Codex", todayPrompts: 3, totalPrompts: 24,
      limits: [{ percent: 0.4 }], accounts: [{ id: "personal" }],
      accountName: "personal", balance: { remaining: 5 }, spend: { amount: 10 }
    }
    var exported = Snapshots.providerSnapshot(source)
    for (var key of ["limits", "accounts", "accountName", "balance", "spend"])
      verify(!(key in exported))
    var remote = { providers: { codex: { todayPrompts: 6, limits: [{ percent: 0.9 }], deviceCount: 2 } } }
    var shown = Records.displayProvider(source, remote)
    compare(shown.limits[0].percent, 0.4)
    compare(shown.balance.remaining, 5)
    compare(shown.spend.amount, 10)
    compare(shown.todayPrompts, 6)
    compare(shown.syncDeviceCount, 2)
  }

  function test_legacySnapshotScopes() {
    var data = Snapshots.aggregateSnapshots([
      { deviceId: "a", providers: {
        local: { scope: "device", todayPrompts: 5, activeDates: ["2026-01-02"] },
        billing: { scope: "account", todayPrompts: 3 }
      } },
      { deviceId: "b", providers: {
        local: { scope: "device", todayPrompts: 7, activeDates: ["2026-01-02", "2026-01-03"] },
        billing: { scope: "account", todayPrompts: 4 }
      } }
    ], function(id) { return id })
    compare(data.deviceCount, 2)
    compare(data.providers.local.todayPrompts, 12)
    compare(data.providers.local.activeDays, 2)
    compare(data.providers.billing.todayPrompts, 4)
  }

  function test_visibleHistoryAndQuotaRows() {
    var history = Records.displayProvider({ id: "local", totalPrompts: 1 })
    verify(Records.providerHasData(history))
    verify(!Records.providerHasSubscription(history))
    var prepaid = Records.displayProvider({ id: "billing", balance: { remaining: "3.25" } })
    verify(Records.providerHasData(prepaid))
    verify(Records.providerHasSubscription(prepaid))
    compare(Records.balanceValue({ remaining: -1 }), null)
    compare(Records.spendValue({ amount: "invalid" }), null)
  }

  function test_reorderVariableHeights() {
    var heights = [40, 80, 60]
    compare(Reorder.dragTargetFor(0, 40, 40, 0, 3, heights), 0)
    compare(Reorder.dragTargetFor(0, 61, 40, 0, 3, heights), 1)
    compare(Reorder.dragTargetFor(0, 500, 40, 1, 3, heights), 2)
    compare(Reorder.dragTargetFor(2, -500, 60, 2, 3, heights), 0)
    compare(Reorder.dropOffset(0, 2, 40, heights), 140)
    compare(Reorder.dropOffset(2, 0, 60, heights), -120)
    compare(Reorder.rowShift(1, 0, 2, 0, 40), -40)
    compare(Reorder.rowShift(1, 2, 0, 0, 60), 60)
    compare(Reorder.rowShift(2, 2, 0, -12, 60), -12)
  }
}
