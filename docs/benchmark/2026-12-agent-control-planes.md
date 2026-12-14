# Agent control planes, December 2026

**Design review for Yylva_ · 14 December 2026**

Start with **A, Inbox** to answer “What needs me?” Open **C, Cockpit**
when a run needs investigation. Keep a large numbered diff and the
changed-file tree on the right for review. **B, Board** is strongest when
the question is “Who can work on the next task?” See the
[three directions and narrow layouts](../design/desktop-directions/README.md).

## Scope

I compared documented workflows and public source snapshots. I did not
run paid clients, time competing installations or test anyone's private
workload. The last column is a design opportunity. None of these sources
can establish a market first. External product names and docs may change.

| Product and primary evidence | Adopt | Avoid | Where Yylva could lead |
|---|---|---|---|
| **Claude Code** · [May 11 preview](https://claude.com/resources/articles/agent-view-in-claude-code) and [agent view](https://code.claude.com/docs/en/agent-view.md) | Keep waiting sessions above running ones. Use Space for a quick look, Enter for full context and a waiting count in the terminal title. | A busy status that makes running jobs look like unanswered questions. | Use the same open-item identity on the bar, CLI and desktop. Acknowledge or snooze once and show the new state everywhere. |
| **Codex app** · [launch and Windows update](https://openai.com/index/introducing-the-codex-app/), [review](https://learn.chatgpt.com/docs/code-review?surface=app) and [worktrees](https://learn.chatgpt.com/docs/environments/git-worktrees) | Name the scope above a diff. Keep staged, unstaged, commit, branch and last-turn changes distinct. Put line comments next to the code. | An Apply action with an ambiguous base. Staging a hunk and applying an integrated tree are different operations. | Show which input tree, verification output and approval a result belongs to. Surface a stale-base refusal before the user can apply. |
| **Google Antigravity** · [2.0 launch](https://antigravity.google/blog/introducing-google-antigravity-2/), [projects](https://antigravity.google/docs/projects/), [artifact review](https://antigravity.google/docs/artifact-review/) and [review scopes](https://antigravity.google/docs/review-changes/) | Treat plans and evidence as reviewable artifacts. Offer both conversation and turn filters. Keep provider selection in the shared model picker. | Treating one agent's edit list as exclusive ownership, or hiding the fact that other work touched a path. | Show the run, task, worker and checkout for every file. Surface overlapping proposals before integration and let the user compare them against the same base. |
| **Conductor** · [first workspace](https://www.conductor.build/docs/first-workspace), [parallel choices](https://www.conductor.build/docs/concepts/parallel-agents) and [diff viewer](https://www.conductor.build/docs/reference/diff-viewer) | Make separate workspaces the clear choice for changes that land independently. Keep review and check failures close to the next action. | An unannounced shared checkout. Avoid a promised setup time without a timed trial. | Offer one Linux launch path from the tray and CLI. Show the resolved project and expected write location before execution. |
| **Vibe Kanban** · [reviewing code](https://vibekanban.com/docs/reviewing-code.md) and [April 10 announcement](https://www.vibekanban.com/blog/shutdown) | Let reviewers filter paths, write line comments and send related feedback together. Use lanes for task flow. | Requiring a hosted coordinator or interpreting a drop into Done as approval. | Let a disconnected client recover the exact review and pending feedback from the local daemon. |
| **Cursor 3 Agents Window** · [interface](https://cursor.com/blog/cursor-3) and [3.0 notes](https://cursor.com/changelog/3-0) | Keep execution environment and repository visible across simultaneous agents. Compare outputs in separate worktrees. | Starting parallel variants without showing who pays for them or how their trees differ. | Compare candidate trees, tests and subscription headroom together. Require an explicit selection before promoting a candidate. |
| **Zed** · [agent panel](https://zed.dev/docs/ai/agent-panel) | Group sessions by project. Keep the current worktree in view and allow per-file review alongside a larger multibuffer view. | Hiding which checkout an editor or terminal will open. | Carry file and line selection across the terminal, floating panel and full review with a stable artifact ID. |
| **Superset / Paradev** · [source snapshot](https://github.com/ParadevAI/Paradev/blob/6ded0b7cea4b2508be6883e1e0d0efeecaf8ef4b/README.md) | Surface session activity and a count for interruptions. Keep terminal, branch and preview associated with each task. | Treating a chime, liveness indicator or terminal exit as evidence of completion. | Link the notification directly to the failed check, changed tree or permission requiring a decision. |
| **Emdash Classic** · [source snapshot](https://github.com/generalaction/emdash/blob/758314853073c3f9c88db676c1e2d70b4bb084cb/README.md) | Make local and SSH context explicit. Carry issue, branch, diff and PR status through the workflow. | Silent changes to an agent's global config or treating remote status as a local permission. | Bind a device ID to one endpoint and transport. Show the destination for every answer, file and retry. Keep hooks opt-in. |
| **Claude Squad** · [source snapshot](https://github.com/smtg-ai/claude-squad/blob/070eb9387cda2be2e64aa1a32ee81be160c457a1/README.md) | Make attach, detach and Tab between preview and diff cheap. Let long work continue when a client closes. | Calling a command “checkout” if it also commits or pauses work. | Separate pause, resume, inspect, apply and undo. Display the resulting revision after each action. |
| **OpenCode** · [terminal reference](https://opencode.ai/docs/cli/tui/) | Ctrl+O for sessions, explicit worktree choice and a fast slash menu. Reuse the selected device's model, skill, agent and command catalogs. | Reimplementing the provider runtime in the view or treating chat history edits as Git rollback. | Route every surface through typed operations and attach a delivery ID to each write. Show unconfirmed delivery separately from failed inference. |
| **VS Code** · [agents overview](https://code.visualstudio.com/docs/agents/overview) | Separate focused chat from concurrent session triage. Identify worktree, local folder and remote host. | Calling Git isolation a security sandbox. It does not constrain network or external filesystem access. | Keep tool permissions and branch isolation visible as separate facts in the same preview. Verify the target again when a user confirms. |

## Corrections to the brief

- Google's [downloads](https://antigravity.google/download/) list Linux
  x64 and ARM64 builds for the Antigravity app as well as the CLI. The
  presence of a download says nothing about the owner's installed version,
  subscription limits or ACP compatibility. The May 19 launch and current
  review scopes are documented. I could not verify the asserted November
  rebuild, a future auto-resolve rule or a universal attribution defect.
  An overlapping edit is a test scenario, independent of vendor claims.
- The Codex app announcement is dated February 2 with a March 4 Windows
  update. The Claude article dates the research preview. Neither proves
  which feature is enabled in a particular account.
- Bloop announced its shutdown and a community-maintained direction for
  Vibe Kanban. That leaves future maintenance uncertain. Superset's
  source URL now leads to Paradev, and the Emdash snapshot identifies
  itself as Classic. The Cursor comparison uses the 3.0 launch material.
- Several tools already support Linux and worktrees. A title count, an
  inbox, a board or a Linux installer alone is a weak differentiator.
  No source establishes “best overall,” zero setup time, universal
  subscription access or a definitive cheapest model.

## Five claims to earn

| Proposed advantage | Proof a person should be able to inspect | Evidence today |
|---|---|---|
| Recoverable unattended work | Kill at every recorded boundary, reconnect and compare effect counts. Surface uncertainty rather than replaying an ambiguous write. | [Fault matrix](../../FAILURE-MATRIX.md) and eight Linux SIGKILL suites. External systems still require reconciliation after an unknown outcome. |
| A common approval and review flow | Display the same goal, exact plan, limits, verification and review for each backend. Resume only when the original destination and revision match. | [Codex fixture](../../tests/e2e/codex.sh) and [owner kit](../../tools/verify-live/README.md). No claim about a live overnight run or Antigravity ACP parity. |
| Usage across subscriptions | Name the source, measurement time and unit. Show unknown quotas as unknown. Do not assume different token or subscription units are comparable. | The [usage crate](../../crates/yylva-usage) and terminal Usage provide a starting point. Provider coverage, freshness and prices need separate evidence. |
| Sessions across devices | Reopen one session from a second surface, check destination identity, rotate credentials and reject reassignment. | [Protocol 10](../protocol-v10.md) and local fixtures cover binding. A real second device remains an owner check. |
| Linux-native workflow | Reach a waiting question, inspect a tree and reopen a project from the tray without losing draft, device or focus. | [Desktop tests](../../tests/qt-tray/tst_Tray.qml) and [terminal tests](../../crates/yylva-tui/tests/terminal.rs) pass in isolation. Capture real focus, theme and latency on the main PC. |

## Decision test

Use the same run in each [mock-up](../design/desktop-directions/README.md).
Find the oldest item requiring input, identify the worker that edited
`inbox.ts`, inspect the failing or passing check, and read the target
tree before deciding. Repeat at 420 pixels. Record navigation steps,
context lost, focus jumps and wrong-target attempts. Compare the layouts
on the same tasks. Do not convert a mock-up into a runtime benchmark.

Prefer existing daemon state, Git, Qt Quick, Ratatui and the Rozenregen
read bridge. The comparison above grants no rights to another app's source
or assets.
