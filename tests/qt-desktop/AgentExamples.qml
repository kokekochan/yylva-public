import QtQuick

// Each test receives a new list. Reordering the bar fixture cannot affect the desktop.
QtObject {
    // Representative output of usage advise --json. The local rules are
    // tested in Rust. This fixture exercises presentation and interaction.
    function advice() {
        return {
            summary: "Reviewed 2 runs and 2 cached snapshots. 2 suggestions.",
            counts: {
                runs: 2, completed_runs: 2, sessions: 2, candidates: 2,
                requested_candidates: 0, unknown_models: 0, retry_tasks: 0,
                snapshots: 2, stale_snapshots: 0, limit_windows: 5, model_buckets: 0
            },
            recommendations: [
                {
                    kind: "model_fit",
                    title: "Try a local command first",
                    evidence: "Completed with brief results. Git status ×2 (recorded Claude Opus).",
                    action: "Use git status --short for Git status. Try a lighter model if you need a summary."
                },
                {
                    kind: "quota",
                    title: "Check capacity before starting a team",
                    evidence: "Claude reported a window at 90% used 2 minutes ago.",
                    action: "Check the reset time before launching parallel work. Leave capacity for verification."
                }
            ],
            limitations: [
                "Provider totals may overlap. They cannot establish the cost of a specific task.",
                "Local rules only. No chat transcripts, per-run billing or automatic model switches."
            ]
        }
    }

    function records() {
        const now = Date.now()
        return [
            { id: "codex", name: "Codex", ready: true, tierLabel: "Pro", limits: [
                { label: "5h window", percent: 0.41, used: 82, limit: 200, unit: "requests",
                    resetsAt: now + 9210000 },
                { label: "7-day", percent: 0.68, resetsAt: now + 299200000 }
            ] },
            { id: "claude", name: "Claude", ready: true, accounts: [
                { id: "one", label: "Studio", active: true, plan: "Max", limits: [
                    { label: "Session (5h)", percent: 0.9, resetsAt: now + 450000 },
                    { label: "Weekly", percent: 0.14 },
                    { title: "Opus Weekly", percent: 0.33 }
                ] },
                { id: "two", label: "Personal", active: false, plan: "Pro", limits: [
                    { label: "Session (5h)", percent: 0.34 }
                ] }
            ] },
            { id: "agy", name: "Gemini", ready: true, tierLabel: "AI Pro" },
            { id: "openrouter", name: "OpenRouter", ready: true,
                balance: { currency: "USD", funded: 80, remaining: 52.22 } },
            { id: "fireworks", name: "Fireworks", ready: true,
                spend: { amount: 48, cap: 100, currency: "USD" } }
        ]
    }
}
