//! Offline observations from daemon snapshots. A run records model choices,
//! not invoices. Never join provider counters to specific runs or emit user text.

mod cache;
mod fit;
#[cfg(test)]
mod tests;

use serde::Serialize;
use yylva_core::{Run, UsageSnapshot};

#[derive(Default, Debug, Serialize)]
pub struct Advice {
    pub summary: String,
    pub counts: Counts,
    pub recommendations: Vec<Recommendation>,
    pub limitations: Vec<String>,
}

#[derive(Default, Debug, Serialize)]
pub struct Counts {
    pub runs: usize,
    pub completed_runs: usize,
    pub sessions: usize,
    pub candidates: usize,
    pub requested_candidates: usize,
    pub unknown_models: usize,
    pub retry_tasks: usize,
    pub snapshots: usize,
    pub stale_snapshots: usize,
    pub limit_windows: usize,
    pub model_buckets: usize,
}

#[derive(Debug, Serialize)]
pub struct Recommendation {
    pub kind: &'static str,
    pub title: &'static str,
    pub evidence: String,
    pub action: String,
}

/// `None` denotes an unavailable read. An empty slice means a successful
/// read with no history. Snapshot timestamps use the daemon's millisecond clock.
pub fn advise(runs: Option<&[Run]>, usage: Option<(&[UsageSnapshot], i64)>) -> Advice {
    let mut report = Advice::default();
    match runs {
        Some([]) => report.limitations.push("No run history yet.".into()),
        Some(rows) => fit::assess(rows, &mut report),
        None => report.limitations.push("Run history unavailable.".into()),
    }
    match usage {
        Some(([], _)) => report.limitations.push("No usage snapshots cached.".into()),
        Some((rows, now)) => cache::assess(rows, now, &mut report),
        None => report.limitations.push("Usage cache unavailable.".into()),
    }
    let counts = &report.counts;
    report.summary = if counts.runs + counts.snapshots == 0 {
        "No local evidence to assess yet.".into()
    } else {
        format!(
            "Reviewed {} and {}. {}.",
            quantity(counts.runs, "run"),
            quantity(counts.snapshots, "cached snapshot"),
            if report.recommendations.is_empty() {
                "No clear change to suggest".into()
            } else {
                quantity(report.recommendations.len(), "suggestion")
            }
        )
    };
    report.limitations.push(
        "Local rules only. No chat transcripts, per-run billing or automatic model switches."
            .into(),
    );
    report
}

fn quantity(n: usize, noun: &str) -> String {
    format!("{n} {noun}{}", if n == 1 { "" } else { "s" })
}
