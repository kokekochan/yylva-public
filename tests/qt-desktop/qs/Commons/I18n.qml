pragma Singleton
import QtQuick

QtObject {
    property string formatLocale: "en_US"
    signal stringsChanged()
    // Keep the host format placeholders so the real usage widgets can
    // substitute account labels, percentages and amounts without warnings.
    readonly property var usageLabels: ({
        "agents.firstBecomesDefault": "First agent becomes default",
        "agents.blockSubscriptions": "Subscriptions",
        "agents.blockProviders": "Pay as you go",
        "agents.addKinds": "Choose a provider",
        "agents.more": "More",
        "agents.spendLast30Days": "Last 30 days",
        "agents.windowSession": "Session",
        "agents.windowWeekly": "Weekly",
        "agents.windowMonthly": "Monthly",
        "agents.durationHoursMinutes": "%1h %2m",
        "agents.durationDaysHours": "%1d %2h",
        "agents.durationMinutes": "%1m",
        "agents.spendEstimated": "≈ %1",
        "agents.spendOfCap": "%1 of %2",
        "agents.spendDay": "%1 · %2",
        "agents.busiestDay": "Busiest on %1",
        "agents.mostlyModel": "Mostly %1",
        "agents.spendThisMonth": "This month",
        "agents.balance": "Balance",
        "agents.theme": "Theme",
        "agents.plugin": "Plugin",
        "agents.app": "App",
        "agents.game": "Game",
        "agents.forgetAccountConfirm": "Sign out of %1?"
    })
    function t(key) { return usageLabels[key] || key.split(".").pop() }
    function tn(key, count) {
        return key === "agents.spendDayTokens" ? "%1 · %2 · %3 tokens" : t(key) + " %1"
    }
    function formatNumber(value, digits) { return Number(value).toFixed(digits || 0) }
}
