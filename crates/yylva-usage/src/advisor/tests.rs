use super::advise;
use crate::parse_records;
use serde_json::{Value, json};
use yylva_core::{Run, RunStatus, SessionPurpose};

const NOW: i64 = 1_800_000_000_000;
const PRIVATE: &str = "private-canary";

fn plan() -> Run {
    serde_json::from_value(json!({
        "id":PRIVATE, "goal":"Please show git status.", "mode":"plan",
        "status":"done", "phase":"done", "revision":3, "generation":0,
        "workspace":"/tmp/private-canary", "repository_root":"", "base_head":"",
        "base_tree":"", "dirty_snapshot":"", "result":PRIVATE,
        "roles":{"orchestrator":"anthropic/claude-opus-4-7"},
        "sessions":[{"session_id":PRIVATE,"purpose":"plan","device_id":"local"}]
    }))
    .unwrap()
}

fn spelling() -> Run {
    let mut run = serde_json::to_value(plan()).unwrap();
    run["mode"] = json!("pair");
    run["goal"] = json!("Fix a typo in README.md");
    run["roles"] = json!({"executor":"claude-sonnet-4-6","verifier":"claude-opus-4-7"});
    run["tasks"] = json!([{
        "id":"a","title":"README typo","description":"Fix a typo in README.md",
        "role":"executor","status":"done","files":["README.md"],"attempts":1,
        "verify_attempts":1,"session_id":"worker","result":PRIVATE,"verdict":"PASS"
    }]);
    run["sessions"] = json!([
        {"session_id":"worker","purpose":"execute","attempt":1,"task_id":"a","model":"openai/gpt-6.3-astra"},
        {"session_id":"verifier","purpose":"verify","attempt":1,"task_id":"a","model":"claude-opus-4-7"}
    ]);
    serde_json::from_value(run).unwrap()
}

#[test]
fn separates_session_records_from_requested_roles_and_groups_actions() {
    let run = plan();
    let mut other = run.clone();
    other.goal = "What branch am I on?".into();
    other.sessions[0].model = "google/gemini-3.1-pro".into();
    let advice = advise(Some(&[run, other, spelling()]), Some((&[], NOW)));
    assert_eq!(advice.counts.runs, 3);
    assert_eq!(advice.counts.sessions, 4);
    assert_eq!(advice.counts.candidates, 3);
    assert_eq!(advice.counts.requested_candidates, 1);
    assert_eq!(advice.recommendations.len(), 1);
    let fit = &advice.recommendations[0];
    assert_eq!(fit.kind, "model_fit");
    for signal in [
        "Git status",
        "current branch",
        "README typo",
        "README typo ×1 (recorded GPT-6)",
        "current branch ×1 (recorded Gemini Pro)",
        "Git status ×1 (requested Claude Opus)",
    ] {
        assert!(fit.evidence.contains(signal), "missing {signal}");
    }
    assert!(fit.action.contains("git status --short"));
    assert!(fit.action.contains("verification"));
    let serialized = serde_json::to_string(&advice).unwrap();
    assert!(!serialized.contains(PRIVATE));
    assert!(!serialized.contains("Please show"));
}

#[test]
fn short_or_premium_alone_is_insufficient() {
    for text in [
        "Design a safe rollback",
        "Show git status and resolve conflicts",
        "git status\nsecurity review",
        "Check status after a breach",
        "Fix a typo in README.md",
    ] {
        let mut row = plan();
        row.goal = text.to_owned();
        assert_eq!(advise(Some(&[row]), None).counts.candidates, 0);
    }
    for model in [
        "gpt-5.3-mini",
        "gpt-5.3-private-canary",
        "claude-haiku-4",
        "gemini-4-neon-low",
        "gemini-3-flash",
        "unknown",
        "/tmp/gpt-5",
        "gpt-5.3\nprivate-canary",
    ] {
        let mut row = plan();
        row.sessions[0].model = model.into();
        let advice = advise(Some(&[row]), None);
        assert!(advice.recommendations.is_empty(), "{model}");
    }
    for change in [
        |r: &mut Run| r.status = RunStatus::Failed,
        |r: &mut Run| r.error = "error".into(),
        |r: &mut Run| r.result = "long".repeat(150),
        |r: &mut Run| r.result.clear(),
        |r: &mut Run| r.result = "Permission denied".into(),
        |r: &mut Run| r.sessions.clear(),
        |r: &mut Run| r.sessions[0].purpose = SessionPurpose::Verify,
        |r: &mut Run| r.sessions[0].generation += 1,
        |r: &mut Run| r.roles.orchestrator.clear(),
        |r: &mut Run| r.sessions.push(r.sessions[0].clone()),
    ] {
        let mut row = plan();
        change(&mut row);
        assert_eq!(advise(Some(&[row]), None).counts.candidates, 0);
    }
}

#[test]
fn limits_edit_advice_to_one_unambiguous_executor() {
    for change in [
        |r: &mut Run| r.tasks[0].files.push("extra".into()),
        |r: &mut Run| r.tasks[0].files[0] = "main.rs".into(),
        |r: &mut Run| r.tasks[0].role = "verifier".into(),
        |r: &mut Run| r.tasks[0].attempts += 1,
        |r: &mut Run| r.tasks[0].verify_attempts += 1,
        |r: &mut Run| r.tasks[0].description = "Fix an auth issue".into(),
        |r: &mut Run| r.tasks[0].depends.push("b".into()),
        |r: &mut Run| r.tasks[0].acceptance.push("Confirm legal terms".into()),
        |r: &mut Run| r.tasks[0].session_id = "other".into(),
        |r: &mut Run| r.sessions[0].purpose = SessionPurpose::Review,
        |r: &mut Run| r.sessions.truncate(1),
        |r: &mut Run| r.sessions[0].model = "gpt-5-mini".into(),
        |r: &mut Run| r.sessions[0].task_id = "other".into(),
        |r: &mut Run| r.sessions[0].generation += 1,
        |r: &mut Run| r.tasks.push(r.tasks[0].clone()),
    ] {
        let mut row = spelling();
        change(&mut row);
        assert_eq!(advise(Some(&[row]), None).counts.candidates, 0);
    }
}

#[test]
fn repeated_attempts_are_reported_per_task_without_inferred_spend() {
    let mut row = spelling();
    row.tasks[0].attempts = 3;
    row.tasks[0].verify_attempts = 2;
    let advice = advise(Some(&[row]), None);
    assert_eq!(advice.counts.retry_tasks, 1);
    assert_eq!(advice.recommendations.len(), 1);
    assert_eq!(advice.recommendations[0].kind, "retry");
}

#[test]
fn repeated_unlabeled_check_gets_a_command_without_a_model_claim() {
    let mut first = plan();
    first.roles.orchestrator.clear();
    first.goal = "Is yylva running?".into();
    let mut other = first.clone();
    other.id = "second".into();
    other.sessions[0].session_id = "second-session".into();
    other.goal = "List runs".into();
    assert!(
        advise(Some(&[first.clone(), other.clone()]), None)
            .recommendations
            .is_empty()
    );
    other.goal = "yylva status".into();
    let report = advise(Some(&[first, other]), None);
    assert_eq!(report.counts.candidates, 0);
    assert_eq!(report.recommendations[0].kind, "local_command");
    assert!(report.recommendations[0].action.contains("yylva status"));
}

#[test]
fn explains_only_the_three_most_frequent_task_and_model_pairs() {
    let mut runs = Vec::new();
    for (i, goal) in [
        "git status",
        "list runs",
        "yylva status",
        "show current branch",
        "list runs",
    ]
    .into_iter()
    .enumerate()
    {
        let mut row = plan();
        row.goal = goal.into();
        row.id = i.to_string();
        row.sessions[0].session_id = i.to_string();
        runs.push(row);
    }
    let advice = advise(Some(&runs), None);
    assert_eq!(advice.counts.candidates, 5);
    assert!(advice.recommendations[0].evidence.contains("run list ×2"));
    assert!(advice.recommendations[0].evidence.contains("1 other case"));
    assert!(advice.recommendations[0].action.contains("yylva run list"));
}

fn cached(value: Value) -> super::Advice {
    advise(Some(&[]), Some((&parse_records(&value, "fixture"), NOW)))
}

#[test]
fn handles_native_caps_legacy_fractions_and_active_accounts_without_summing() {
    let advice = cached(json!([
        {"source":"local","provider_id":"codex","collected_at":NOW,
         "limits":[{"name":PRIVATE,"used":4,"limit":5}]},
        {"providerId":"claude","fetchedAt":NOW-120000,
         "limits":[{"percent":84}],"accounts":[
           {"active":true,"id":PRIVATE,"limits":[{"percent":0.93}]},
           {"active":false,"id":PRIVATE,"limits":[{"percent":99}]}
         ]}
    ]));
    assert_eq!(advice.counts.limit_windows, 3);
    assert_eq!(advice.recommendations.len(), 1);
    let quota = &advice.recommendations[0];
    assert_eq!(quota.kind, "quota");
    assert!(quota.evidence.contains("Claude"));
    assert!(quota.evidence.contains("93%"));
    assert!(quota.evidence.contains("2 minutes ago"));
    assert!(!serde_json::to_string(&advice).unwrap().contains(PRIVATE));
}

#[test]
fn stale_future_expired_and_unmeasured_windows_cannot_trigger_pressure() {
    let advice = cached(json!([
        {"id":"a","stale":true,"fetchedAt":NOW,"limits":[{"percent":90}]},
        {"id":"b","fetchedAt":NOW-3600001,"limits":[{"percent":90}]},
        {"id":"c","fetchedAt":NOW+1,"limits":[{"percent":90}]},
        {"id":"d","fetchedAt":NOW,"limits":[{"percent":90,"resetsAt":NOW}]},
        {"id":"e","fetchedAt":NOW,"limits":[{"used":5000,"unit":"requests"}]},
        {"id":"f","fetchedAt":NOW,"limitsStale":true,"limits":[{"percent":98}]},
        {"id":"g","fetchedAt":NOW,"limitsFetchedAt":NOW-3600001,"limits":[{"percent":99}]},
        {"id":"h","fetchedAt":NOW,"accounts":[{"limitsStale":true,"limits":[{"percent":90}]}]}
    ]));
    assert_eq!(advice.counts.snapshots, 8);
    assert_eq!(advice.counts.stale_snapshots, 3);
    assert_eq!(advice.counts.limit_windows, 0);
    assert!(advice.recommendations.is_empty());
}

#[test]
fn check_the_time_of_the_measurement_not_the_time_of_the_refresh() {
    let advice = cached(json!([
        {"id":"a","fetchedAt":NOW,"limitsFetchedAt":null,"limits":[{"percent":91}]},
        {"id":"b","fetchedAt":NOW,"limitsFetchedAt":"invalid","limits":[{"percent":92}]},
        {"id":"c","fetchedAt":NOW,"limitsFetchedAt":"2027-01-15T07:59:59+01:00","limits":[{"percent":93}]},
        {"id":"d","fetchedAt":"1800000000","limits":[{"percent":94,"resetsAt":"2027-01-15T08:00:00Z"}]},
        {"source":"local","provider_id":"e","collected_at":NOW,"limits":[{"name":"Hour","limit":200}]},
        {"source":"local","provider_id":"f","collected_at":"2027-01-15T07:59:59.500Z",
         "limits":[{"name":"Hour","limit":"200","percent":"0.85","resets_at":"2027-01-15T09:00:01+01:00"}]}
    ]));
    assert_eq!(advice.counts.snapshots, 6);
    assert_eq!(advice.counts.stale_snapshots, 0);
    assert_eq!(advice.counts.limit_windows, 1);
    assert_eq!(advice.recommendations.len(), 1);
    assert!(advice.recommendations[0].evidence.contains("85%"));
}

#[test]
fn uses_typed_token_pairs_only_and_keeps_model_names_private() {
    let advice = cached(json!({
        "id":PRIVATE, "fetchedAt":NOW, "modelUsage":{
            (PRIVATE):{"inputTokens":16000,"outputTokens":1000,"cacheReadInputTokens":999999},
            "unknown":700000
        }
    }));
    assert_eq!(advice.counts.model_buckets, 1);
    let context = &advice.recommendations[0];
    assert_eq!(context.kind, "context");
    assert!(context.evidence.contains("16000"));
    let output = serde_json::to_string(&advice).unwrap();
    assert!(!output.contains(PRIVATE));
    assert!(!output.contains("999999"));
    assert!(!output.contains("700000"));
}

#[test]
fn daily_averages_require_enough_paired_prompt_and_token_evidence() {
    let mut data = json!({"id":"codex","fetchedAt":NOW,"todayPrompts":5,"todayTotalTokens":100000});
    let advice = cached(data.clone());
    assert_eq!(advice.recommendations[0].kind, "context");
    data["hasPromptStats"] = json!(false);
    assert!(cached(data.clone()).recommendations.is_empty());
    data["hasPromptStats"] = json!(true);
    data["todayPrompts"] = json!(4);
    assert!(cached(data).recommendations.is_empty());
}

#[test]
fn largest_input_bucket_keeps_its_label_but_is_never_attributed_to_a_run() {
    let rows = parse_records(
        &json!({
            "id":"codex","fetchedAt":NOW,"modelUsage":{
                "openai/gpt-5.3-codex":{"inputTokens":80000,"outputTokens":10000},
                (PRIVATE):{"inputTokens":12000,"outputTokens":1000},
                "unknown":{"inputTokens":900000,"outputTokens":0}
            }
        }),
        "fixture",
    );
    let report = advise(Some(&[plan()]), Some((&rows, NOW)));
    let task = &report.recommendations[0];
    let context = &report.recommendations[1];
    assert!(task.evidence.contains("requested Claude Opus"));
    assert!(!task.evidence.contains("GPT-5"));
    assert!(
        context
            .evidence
            .contains("80000 input and 10000 output tokens for GPT-5")
    );
    assert!(!context.evidence.contains("Claude Opus"));
}

#[test]
fn unavailable_and_empty_evidence_are_distinct_and_output_is_bounded() {
    let none = advise(None, None);
    let empty = advise(Some(&[]), Some((&[], NOW)));
    assert_ne!(none.limitations, empty.limitations);
    assert!(empty.recommendations.is_empty());
    let many = advise(Some(&vec![plan(); 400]), None);
    assert_eq!(many.counts.runs, 100);
    assert_eq!(many.counts.candidates, 100);
    assert_eq!(many.recommendations.len(), 1);
}
