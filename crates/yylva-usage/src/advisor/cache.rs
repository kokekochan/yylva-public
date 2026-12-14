//! Compare individual observations instead of adding potentially overlapping
//! account and device data. No provider counter is attributed to a run.

use super::{Advice, Recommendation, fit::family, quantity};
use crate::{legacy_record, timestamp_ms};
use serde_json::Value;
use yylva_core::UsageSnapshot;

const HOUR_MS: i64 = 3_600_000;

fn source(provider: &str) -> &'static str {
    match provider {
        "codex" => "Codex",
        "openai" => "OpenAI",
        "claude" => "Claude",
        "anthropic" => "Anthropic",
        "gemini" => "Gemini",
        "agy" | "antigravity" => "Antigravity",
        "copilot" | "github-copilot" => "Copilot",
        _ => "One provider",
    }
}

#[derive(Default)]
struct Usage {
    pressure: Option<(f64, &'static str, i64)>,
    input_heavy: Option<(u64, u64, &'static str, &'static str)>,
    average: Option<(u64, u64, &'static str)>,
}

impl Usage {
    fn limits(
        &mut self,
        data: &Value,
        provider: &'static str,
        now: i64,
        fetched: i64,
        report: &mut Advice,
    ) {
        let age = now.saturating_sub(fetched);
        if fetched <= 0
            || !(0..=HOUR_MS).contains(&age)
            || data["limitsStale"] == true
            || data["stale"] == true
            || data["ready"] == false
        {
            return;
        }
        let Some(windows) = data["limits"].as_array() else {
            return;
        };
        for window in windows {
            let reset = window["resetsAt"].as_i64().unwrap_or_default();
            if reset != 0 && reset <= now {
                continue;
            }
            let Some(share) = window["percent"]
                .as_f64()
                .filter(|n| n.is_finite() && *n >= 0.0)
            else {
                continue;
            };
            report.counts.limit_windows += 1;
            if share >= 0.8 && self.pressure.is_none_or(|(prev, ..)| share > prev) {
                self.pressure = Some((share, provider, age / 60_000));
            }
        }
    }

    fn observe(&mut self, row: &UsageSnapshot, now: i64, report: &mut Advice) {
        let age = now.saturating_sub(row.collected_at);
        if row.stale || row.collected_at <= 0 || !(0..=HOUR_MS).contains(&age) {
            report.counts.stale_snapshots += 1;
            return;
        }

        let provider = source(&row.provider_id);
        // Share the native/legacy normalization used by the desktop. Nested
        // account windows may carry an independent freshness marker.
        let data = legacy_record(row);
        let fetched = timestamp_ms(data.get("limitsFetchedAt"));
        self.limits(&data, provider, now, fetched, report);
        if data["limitsStale"] != true
            && data["ready"] != false
            && let Some(accounts) = data["accounts"].as_array()
        {
            for account in accounts.iter().filter(|a| a["active"] != false) {
                let stamp = account
                    .get("limitsFetchedAt")
                    .or_else(|| account.get("fetchedAt"));
                let at = if stamp.is_some() {
                    timestamp_ms(stamp)
                } else {
                    fetched
                };
                self.limits(account, provider, now, at, report);
            }
        }

        let stats = &row.metadata["stats"];
        if let Some(models) = stats["modelUsage"].as_object() {
            for (id, bucket) in models {
                // Older collectors also return untyped scalar counts. Treat
                // only explicitly labeled token pairs as token evidence.
                let (Some(input), Some(output)) = (
                    bucket["inputTokens"].as_u64(),
                    bucket["outputTokens"].as_u64(),
                ) else {
                    continue;
                };
                report.counts.model_buckets += 1;
                if input >= 10_000
                    && output > 0
                    && input / output >= 8
                    && self.input_heavy.is_none_or(|(prev, ..)| input > prev)
                {
                    self.input_heavy =
                        Some((input, output, provider, family(id).unwrap_or("one model")));
                }
            }
        }
        if row.metadata["has_prompt_stats"] == false || stats["hasPromptStats"] == false {
            return;
        }
        if let (Some(tokens), Some(prompts)) = (
            stats["todayTotalTokens"].as_u64(),
            stats["todayPrompts"].as_u64(),
        ) && prompts >= 5
            && tokens / prompts >= 20_000
            && self
                .average
                .is_none_or(|(t, p, _)| tokens / prompts > t / p)
        {
            self.average = Some((tokens, prompts, provider));
        }
    }

    fn recommend(&self, report: &mut Advice) {
        if let Some((share, provider, age)) = self.pressure {
            let percent = if share > 1.0 {
                "over 100".into()
            } else {
                ((share * 100.0).floor() as u32).to_string()
            };
            let when = if age == 0 {
                "under a minute ago".into()
            } else {
                format!("{} ago", quantity(age as usize, "minute"))
            };
            report.recommendations.push(Recommendation {
                kind: "quota",
                title: "Check capacity before starting a team",
                evidence: format!("{provider} reported a window at {percent}% used {when}."),
                action: "Check the reset time before launching parallel work. Leave capacity for verification.".into(),
            });
        }
        let evidence = if let Some((input, output, provider, model)) = self.input_heavy {
            format!(
                "{provider} reported {input} input and {output} output tokens for {model}. Separate cache counters are excluded."
            )
        } else if let Some((tokens, prompts, provider)) = self.average {
            format!(
                "{provider} reported {tokens} tokens across {prompts} prompts in one daily snapshot."
            )
        } else {
            return;
        };
        report.recommendations.push(Recommendation {
            kind: "context",
            title: "Check how much context carries over",
            evidence,
            action: "Try a fresh chat for unrelated requests. Keep context for deep analysis and compare similar tasks.".into(),
        });
    }
}

pub(super) fn assess(rows: &[UsageSnapshot], now: i64, report: &mut Advice) {
    let mut usage = Usage::default();
    report.counts.snapshots = rows.len();
    for row in rows {
        usage.observe(row, now, report);
    }
    usage.recommend(report);
    if report.counts.stale_snapshots > 0 {
        report.limitations.push(format!(
            "Excluded {} marked stale, over one hour old or missing a reliable timestamp.",
            quantity(report.counts.stale_snapshots, "snapshot")
        ));
    }
    if report.counts.snapshots > report.counts.stale_snapshots {
        report.limitations.push(
            "Provider totals may overlap. They cannot establish the cost of a specific task."
                .into(),
        );
    }
}
