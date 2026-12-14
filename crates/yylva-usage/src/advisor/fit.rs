//! Conservative model-fit suggestions. A short prompt alone says little:
//! require a narrow intent, a completed run and a matching session.

use super::{Advice, Recommendation, quantity};
use std::cmp::Reverse;
use std::collections::BTreeMap;
use yylva_core::{Run, RunSession, RunStatus, SessionPurpose, TaskStatus};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Routine {
    GitStatus,
    Branch,
    DaemonStatus,
    Runs,
    Spelling,
}

impl Routine {
    fn label(self) -> &'static str {
        match self {
            Self::GitStatus => "Git status",
            Self::Branch => "current branch",
            Self::DaemonStatus => "daemon status",
            Self::Runs => "run list",
            Self::Spelling => "README typo",
        }
    }

    fn command(self) -> Option<&'static str> {
        match self {
            Self::GitStatus => Some("git status --short"),
            Self::Branch => Some("git branch --show-current"),
            Self::DaemonStatus => Some("yylva status"),
            Self::Runs => Some("yylva run list"),
            Self::Spelling => None,
        }
    }

    // Match complete short requests. "Check git status and investigate a
    // conflict" needs judgment, even if its answer happened to be short.
    fn parse(text: &str) -> Option<Self> {
        if text.len() > 96 || text.contains(['\n', '\r']) {
            return None;
        }
        let text = text
            .trim()
            .trim_end_matches(['?', '.', '!'])
            .to_ascii_lowercase();
        let text = text.strip_prefix("please ").unwrap_or(&text);
        Some(match text {
            "git status"
            | "git status --short"
            | "git status -sb"
            | "show git status"
            | "check git status"
            | "what is the git status"
            | "show me git status" => Self::GitStatus,
            "git branch --show-current"
            | "show current branch"
            | "show the current branch"
            | "what branch am i on"
            | "what is the current branch" => Self::Branch,
            "yylva status" | "check yylva status" | "is yylva running" => Self::DaemonStatus,
            "yylva run list" | "list runs" | "show recent runs" | "list recent runs" => Self::Runs,
            "fix typo in readme"
            | "fix a typo in readme"
            | "fix a typo in the readme"
            | "fix a typo in readme.md"
            | "fix typo in readme.md"
            | "fix readme typo"
            | "readme typo"
            | "fix typos in readme.md" => Self::Spelling,
            _ => return None,
        })
    }
}

/// Map recognizable labels to fixed public names. No custom model identifier
/// enters the report. These are comparison candidates, never price tiers.
pub(super) fn family(id: &str) -> Option<&'static str> {
    if id.len() > 128
        || id.starts_with('/')
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_. /".contains(&b))
    {
        return None;
    }
    let lower = id.rsplit('/').next()?.to_ascii_lowercase();
    let name = lower.strip_prefix("anthropic.").unwrap_or(&lower);
    let mut parts = name.split(['-', '_', '.', ' ']);
    let first = parts.next()?;
    let rest = parts.collect::<Vec<_>>();
    if !rest.iter().all(|part| {
        (!part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
            || matches!(
                *part,
                "opus" | "sonnet" | "pro" | "preview" | "astra" | "codex" | "latest" | "max"
            )
    }) {
        return None;
    }
    match first {
        "claude" if rest.contains(&"opus") => Some("Claude Opus"),
        "claude" if rest.contains(&"sonnet") => Some("Claude Sonnet"),
        "gpt" if rest.first() == Some(&"5") => Some("GPT-5"),
        "gpt" if rest.first() == Some(&"6") => Some("GPT-6"),
        "gemini" if rest.contains(&"pro") => Some("Gemini Pro"),
        "o1" | "o3" => Some("OpenAI reasoning"),
        _ => None,
    }
}

fn brief_success(text: &str) -> bool {
    if text.len() > 512 || text.trim().is_empty() || text.lines().count() > 12 {
        return false;
    }
    let lower = text.to_ascii_lowercase();
    ![
        "failed",
        "error",
        "conflict",
        "denied",
        "cannot",
        "can't",
        "unable",
        "could not",
        "warning",
    ]
    .iter()
    .any(|signal| lower.contains(signal))
}

fn candidate(run: &Run) -> Option<(Routine, &RunSession, &str)> {
    if run.status != RunStatus::Done || !run.error.is_empty() {
        return None;
    }
    let routine = Routine::parse(&run.goal)?;
    if routine != Routine::Spelling {
        let [session] = run.sessions.as_slice() else {
            return None;
        };
        return (run.mode == "plan"
            && run.tasks.is_empty()
            && session.purpose == SessionPurpose::Plan
            && session.generation == run.generation
            && !session.session_id.is_empty()
            && brief_success(&run.result))
        .then_some((routine, session, &run.roles.orchestrator));
    }

    // A verified, isolated spelling edit is the only executor case. Verification
    // itself, code changes and multi-task plans remain outside this rule.
    let [task] = run.tasks.as_slice() else {
        return None;
    };
    let [path] = task.files.as_slice() else {
        return None;
    };
    if !matches!(run.mode.as_str(), "pair" | "team" | "boost")
        || !path.eq_ignore_ascii_case("README.md")
        || task.role != "executor"
        || task.status != TaskStatus::Done
        || !task.depends.is_empty()
        || !task.acceptance.is_empty()
        || run
            .plan
            .as_ref()
            .is_some_and(|p| !p.notes.is_empty() || !p.acceptance.is_empty())
        || !task.error.is_empty()
        || task.attempts != 1
        || task.verify_attempts != 1
        || !run.sessions.iter().any(|s| {
            s.purpose == SessionPurpose::Verify
                && s.task_id == task.id
                && s.generation == run.generation
                && s.attempt == task.attempts
                && !s.session_id.is_empty()
                && s.session_id != task.session_id
        })
        || task.session_id.is_empty()
        || !brief_success(&task.result)
        || Routine::parse(&task.description) != Some(routine)
        || Routine::parse(&task.title) != Some(routine)
    {
        return None;
    }
    let session = run.sessions.iter().find(|s| {
        s.purpose == SessionPurpose::Execute
            && s.task_id == task.id
            && s.generation == run.generation
            && s.attempt == task.attempts
            && s.session_id == task.session_id
    })?;
    Some((routine, session, &run.roles.executor))
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Example {
    routine: Routine,
    requested_only: bool,
    family: &'static str,
}

fn recommendation(examples: BTreeMap<Example, usize>) -> Recommendation {
    // Keep the label attached to its actual task class, even in a mixed
    // history. Bound the text shown in the narrow Agents panel.
    let mut ranked = examples.into_iter().collect::<Vec<_>>();
    ranked.sort_by_key(|(_, n)| Reverse(*n));
    let mut evidence = "Completed with brief results.".to_owned();
    for (sample, n) in ranked.iter().take(3) {
        let source = if sample.requested_only {
            "requested"
        } else {
            "recorded"
        };
        evidence.push_str(&format!(
            " {} ×{n} ({source} {}).",
            sample.routine.label(),
            sample.family
        ));
    }
    let omitted = ranked.iter().skip(3).map(|(_, n)| n).sum::<usize>();
    if omitted > 0 {
        evidence.push_str(&format!(" Plus {}.", quantity(omitted, "other case")));
    }
    let first = ranked[0].0.routine;
    let (title, mut action) = if let Some(command) = first.command() {
        (
            "Try a local command first",
            format!(
                "Use {command} for {}. Try a lighter model if you need a summary.",
                first.label()
            ),
        )
    } else {
        (
            "Compare models for spelling edits",
            "Try a lighter model for the next README typo.".into(),
        )
    };
    if ranked.iter().any(|(s, _)| s.routine == Routine::Spelling) {
        action.push_str(" Keep verification and review the diff.");
    }
    Recommendation {
        kind: "model_fit",
        title,
        evidence,
        action,
    }
}

pub(super) fn assess(rows: &[Run], report: &mut Advice) {
    let counts = &mut report.counts;
    let mut found = BTreeMap::new();
    let mut unlabeled = BTreeMap::new();
    for run in rows.iter().take(100) {
        counts.runs += 1;
        counts.completed_runs += usize::from(run.status == RunStatus::Done);
        counts.sessions += run.sessions.len();
        counts.unknown_models += run
            .sessions
            .iter()
            .filter(|s| s.model.trim().is_empty())
            .count();
        counts.retry_tasks += run
            .tasks
            .iter()
            .filter(|t| t.attempts > 1 || t.verify_attempts > 1)
            .count();
        let Some((task, session, requested)) = candidate(run) else {
            continue;
        };
        let request_only = session.model.trim().is_empty();
        if request_only
            && requested.trim().is_empty()
            && let Some(command) = task.command()
        {
            *unlabeled.entry((task, command)).or_insert(0_usize) += 1;
            continue;
        }
        let Some(name) = family(if request_only {
            requested
        } else {
            &session.model
        }) else {
            continue;
        };
        *found
            .entry(Example {
                routine: task,
                requested_only: request_only,
                family: name,
            })
            .or_default() += 1;
        counts.candidates += 1;
        counts.requested_candidates += usize::from(request_only);
    }
    if counts.candidates > 0 {
        report.recommendations.push(recommendation(found));
    } else if let Some(((task, command), n)) = unlabeled.into_iter().max_by_key(|(_, n)| *n)
        && n >= 2
    {
        // The default Plan command may record no model at all. Recommend the
        // equivalent local read without implying a particular model was used.
        report.recommendations.push(Recommendation {
            kind: "local_command",
            title: "Use a command for repeated checks",
            evidence: format!(
                "{n} brief Plan results for {} had no model label.",
                task.label()
            ),
            action: format!("Try {command} directly for the next check."),
        });
    }
    if counts.retry_tasks > 0 {
        report.recommendations.push(Recommendation {
            kind: "retry",
            title: "Review repeated attempts",
            evidence: format!(
                "{} had multiple execution or verification attempts.",
                quantity(counts.retry_tasks, "task")
            ),
            action: "Inspect failures and narrow the next task before retrying. Keep independent verification.".into(),
        });
    }
    if counts.unknown_models > 0 {
        report.limitations.push(format!(
            "Missing model labels on {}. Role requests cannot confirm actual use.",
            quantity(counts.unknown_models, "session")
        ));
    }
    if counts.runs == 100 {
        report
            .limitations
            .push("Only the latest 100 runs are visible.".into());
    }
}
