# Failure matrix

This matrix records the failure behavior exercised by the test suite. "Handled"
means the daemon returns an error or a defined degraded state without losing
last-known-good data, corrupting a repository, or advancing a run on a stale
callback.

| Area | Failure | Expected behavior | Evidence |
|---|---|---|---|
| Protocol | v10 client meets another protocol | Exact-version rejection with a clear error | `crates/yylva-client/src/lib.rs` |
| Database | Future schema | Refuse to open; never downgrade | `state::tests::rejects_future_schema` |
| Database | v2, v3 or v4 database | In-place migration to schema 5 | `migrates_v2_to_current_schema`, `migrates_v3_to_current_schema_with_roadmap_tables`, `upgrade_preserves_v4_runs_and_v5_notes_across_restart` |
| Provider | Arbitrary method or upstream URL supplied | Refuse before upstream contact | `wire_tests::v10_removed_or_invalid_operations_never_reach_a_provider`, `tests/e2e/boundaries.sh` |
| Device | Changed origin, transport or stale device ID | Reject before credential lookup, even across removal | `device_pin::tests`, `wire_tests::device_id_survives_removal_without_sending_old_credentials_to_a_different_server` |
| Session | Concurrent first write from different devices | One owner and one outgoing request | `wire_tests::first_session_write_claims_one_paired_destination_before_sending` |
| Journal | Kill after intent or effect, or inside receipt transaction | Replay a committed result, reject ambiguous attempts | `wire_tests::sigkill_journal_*`, `journal::tests` |
| RPC | Lost reply, same request ID, different transport | Reuse the automation receipt and reject changed input | `wire_tests::sigkill_journal_at_each_automation_step_is_safe_across_rpc_transports` |
| Scheduler | Process killed around dispatch | Count the attempt once and stop an uncertain executor | `scheduler_sigkill_matrix`, `tests/e2e/codex.sh` |
| Review | Interrupted apply or undo | Inspect approved tree and actual checkout on retry. Do not overwrite user changes. | `reviews::crash`, `reviews::regressions`, `yylva-git/src/review_match.rs` |
| Native tools | Symlink or hard link escape, oversized output, timeout, cancellation or storage failure | Reject unsafe files, bound output, stop shell group and surface failure | `yylva-runtime/src/tool_tests.rs` |
| Approval | Stale revision, graph hash, generation | Conflict; no task is scheduled | `tests::run_routes_create_plan_and_enforce_approval_revisions`, `store::tests::run_round_trips_and_approval_is_atomic` |
| Planning | Malformed/non-JSON planner output | Run fails once; no repeated scheduling loop | `runs::engine_tests::invalid_planner_output_fails_run_instead_of_looping` |
| Planning | Dirty workspace | Mutating run rejected unless explicitly allowed; clean snapshot captured | `runs::engine_tests::dirty_workspace_is_rejected_by_default`, `yylva-git::dirty_snapshot_records_untracked_files` |
| Execution | Backend/session failure | Retry eligible failures within `max_attempts`. Stop ambiguous work. Codex permits one automatic attempt. | `RunEngine::handle_task_failure`, `runs::engine_tests::*` |
| Verification | Failed/empty verifier result | Retry verification, then fail; never treat a non-PASS verdict as success | `runs::tests::verdict_uses_the_last_pass_or_fail_line` |
| Verification | Verifier provider error | Verifier session is read-only and failure is surfaced without leaking the provider body | `yylva-runtime::provider_failures_do_not_leak_response_bodies` |
| Dependencies | Missing prerequisite worktree | Task/run fails instead of silently using the wrong base | `RunEngine::schedule_ready` |
| Integration | Multi-file or untracked changes | Every file patch is applied to the isolated integrated tree | `reviews::tests::multi_file_review_applies_and_undoes_exactly`, `yylva-git` tests |
| Review | Stale tree hash | Apply rejected before touching the user's files | `ReviewEngine::apply` |
| Review | Dirty user workspace | Apply rejected; user changes are never overwritten | `ReviewEngine::apply` |
| Review | Apply replay | Idempotent response; patch is not applied twice | `reviews::tests::multi_file_review_applies_and_undoes_exactly` |
| Review | Undo | Reverse only the reviewed patch; user index is not staged | `reviews::tests::multi_file_review_applies_and_undoes_exactly` |
| Paths | `..`, absolute paths, symlinks, sensitive files | Rejected by Git, review, and native runtime boundaries | `yylva-git::patch_path_validation_rejects_traversal`, `reviews::tests::rejects_unsafe_comment_paths`, `yylva-runtime::paths_and_secrets_are_confined_to_workspace` |
| Usage | Source transport failure | Keep last-known-good payload, mark stale, advise retry | `usage::tests::failed_refresh_preserves_last_good_snapshot_as_stale` |
| Usage | Concurrent refreshes | One upstream probe; waiters share the result | `usage::tests::concurrent_refreshes_are_single_flight` |
| Usage | Out-of-order observations | Older observations cannot overwrite newer ones | `store::save_usage` conditional upsert |
| Usage | Account/device aggregation | Device values sum; account values use max; active dates union | `yylva-usage::aggregation_sums_devices_and_takes_account_maximum` |
| Usage | Legacy export traversal | Provider IDs are sanitized and writes stay in the target directory | `usage::tests::export_is_confined_to_requested_directory` |
| Remote | Non-loopback HTTP | Rejected unless explicitly marked as an insecure migration device | `yylva-opencode::non_loopback_http_urls_are_rejected_by_default`, daemon device validation |
| Remote | Credential disclosure | `Debug` and provider error bodies redact credentials/payloads | `yylva-opencode::debug_output_redacts_credentials`, `yylva-runtime::provider_failures_do_not_leak_response_bodies` |
| Remote | One offline device | Device probes run concurrently with a bounded timeout | `lib::list_devices` |
| Remote | Offline session fallback | Cached sessions are filtered by the requested device | `lib::list_sessions` |
| Secrets | Device migration | Plaintext credentials move to mode-0600 secret storage; failures are reported | `lib::migrate_device_secrets`, `FileSecretStore` tests |
| Diagnostics | Secret canaries | Tokens, passwords, paths, and raw database content are excluded/redacted | `yylva-diagnostics` tests |
| Installer | Malicious rollback manifest | Destination allowlist and payload-prefix validation before any deletion | `install::tests::rollback_*` |
| Installer | Decoy/secret files in source tree | Staging uses an extension/name allowlist, not a wholesale copy | `tests/e2e/install-profile.sh` |
| QML boundary | Competing scheduler/direct credentials | Static boundary test fails the build | `tests/e2e/boundaries.sh` |
| QML boundary | Embedded panel packaging or stale callbacks | Stage the tracked files and check device changes offscreen | `tests/e2e/install-profile.sh`, `tests/e2e/qml.sh`. Full desktop rendering remains open. |

## Manual verification still remaining

- Production OpenCode execute/verify/review smoke with the real provider
  (read-only production Plan and isolated mock-provider Team flows are done).
- Real remote-device transport over the owner-approved network path.
- Native provider inference against a real OpenAI-compatible or Anthropic
  endpoint, including cancellation and a long-running tool call.
