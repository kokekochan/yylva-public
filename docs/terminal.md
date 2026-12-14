# Yylva in a terminal

Right-click the green Algiz or the green **%** usage widget to open a
dedicated terminal. To use your current terminal, run `yylva` or `yylva tui`.
`yylva tui --dashboard` opens Runs directly. All three use the matched
`yylva-tui` binary and authenticated [v10 daemon](protocol-v10.md).
`yylva terminal` is the same launcher the widget uses.

The trees sway around a still **ᛉ** until the first message. The mark
scales down in narrow windows. Set `YYLVA_REDUCED_MOTION=1` before
launch to stop the wind. The small **ᛉ** beside `yylva_` stays visible
in chat and on the dashboard.

Both marks use Yylva Green (`#5eea8c`) by default. In System mode the
launcher passes the selected accent to `yylva-tui` through `YYLVA_ACCENT`
as `#rrggbb`. Missing or invalid values fall back to green. The trees,
prompts, messages and diffs stay black, white and gray. A terminal you
already opened keeps its existing window class and border.

## Start a chat

At Home the forest asks “What repo are we working in today?” A project
prompt asks what should change there. A fresh local conversation uses
the [connection saved on the desktop](chat-profiles.md), if any. Type
`/setup` for directions to that editor. Look for the provider as well as
the model before sending. A chat-only gateway has no run or shell tools.

Enter `/plan`, `/goal`, `/swarm` or `/boost` without a goal for local
questions on scope, ownership and tests. Include relevant answers in
the goal or press Esc to dismiss. No job starts until you submit a goal.

1. A bar launch starts in Home with **local read-only Plan** selected.
   For project work, type `/workspace ~/Projects/example` and press Enter.
   Starting `yylva` inside a project uses that folder. A team run needs
   a Git repository. Home and an existing remote session stay separate.
2. Use **Ctrl+K** to choose a model. `/effort` offers variants advertised
   by that model. `/agent` and `/skill` use the same workspace catalogs
   as the desktop. Pick the model before the first message in a Plan.
3. Type your message. **Ctrl+J** adds a line. **Enter** sends. **Ctrl+U**
   clears the whole draft. **Ctrl+C** clears a draft or exits when empty.
   A paste inserts data without submitting it. Multiline commands are refused.
4. **Ctrl+O** resumes a session on the current device. The dashboard's
   Sessions view can open an existing session. Use `/new` for a new local
   chat. `/connect` retries daemon discovery. `/refresh` restores a cleared
   transcript. `/clear` only clears the local view.

If delivery is uncertain, **Ctrl+R** retries the same operation with
its original ID. An acknowledged session stays open if the first message
fails. Inspect the session before editing or discarding an unconfirmed
draft. Retry IDs live in this process. An interrupted daemon may require
[reconciliation](protocol-v10.md). With no failed request, Ctrl+R opens
local recent prompts. Prompts with images are excluded from this history.

## Paste a screenshot

Use **Ctrl+V** inside the prompt. `/paste-image` also works if the
terminal emulator takes the key. A numbered attachment appears above
the draft. Type a question, then press **Enter**. An image sent alone
uses “Describe this image.” **Alt+Backspace** removes the latest
picture while keeping your text. Backspace on an empty prompt does the
same. `/detach 1` removes the first attachment. `/detach all` removes all.

- Clipboard access happens only on request. On Wayland the client calls
  [wl-paste](https://github.com/bugaevc/wl-clipboard). On X11 it calls
  [xclip](https://github.com/astrand/xclip). Both are external programs.
  Text-only clipboards paste text. Terminal bracketed paste also accepts text.
- `/attach /absolute/path/image.png` works without a clipboard. Use
  PNG, JPEG or WebP. Up to three files fit in the **1 MiB combined**
  input budget. The limit leaves space for base64 and JSON. A draft
  can contain up to 64 KiB of text. The client checks file signatures
  and bounds clipboard reads. It does not save a temporary image.
- Image turns use the existing OpenCode backend and an image-capable
  model. If a catalog explicitly excludes images, or the active backend
  lacks support, the draft stays local. A model with unknown capabilities
  may still reject the request. Check the device in the footer before
  sending. The destination receives the image as an inline file and may
  retain it in the session. Do not send secrets.

## Commands

Use **F1**, **Ctrl+P** or `/help` to search. Tab completes a command.
The terminal compiles the [desktop aliases](../apps/desktop/Slash.js).
The picker includes terminal actions. A desktop-only operation, such as
dictation, system update, shell setup or service restart, directs you
back to the desktop. `/commands` browses OpenCode commands.
`/command NAME TEXT` sends one to the open session.

| Task | Command |
|---|---|
| Plan a change | `/plan GOAL` |
| Preview a team run, then approve once | `/goal GOAL`, `/swarm GOAL`, `/boost GOAL` |
| Queue a separate local session | `/background PROMPT` or `/watch PROMPT`. Watch submits one prompt. |
| Find background work | `/jobs` filters recent sessions with the desktop's Background or Watch title prefix. |
| Manage a chat | `/rename TITLE`, `/fork`, `/archive`, `/compact`, `/stop` |
| Delete the current chat | `/delete` twice within ten seconds. Esc cancels the first request. |
| Export locally | `/export` saves visible Markdown with image names. `/export-json` saves the full backend export and can include sensitive content. Files use mode 0600 in the profile state directory. |
| Inspect permissions and questions | `/safety`, `/allow ID` for one request, `/deny ID`, `/answer`, `/answer ID JSON`, `/cancel-form ID` |
| Inspect the workspace | `/service`, `/config`, `/integrations`, `/mcp`, `/plugins`, `/worktrees`, `/vcs` |
| Inspect a session | `/diff`, `/stats` |
| Open a manager view | `/runs`, `/runs RUN_ID`, `/inbox`, `/review RUN_ID`, `/usage`, `/changes`, `/ratchet` |
| Run the matching CLI | `/cli help`, `/cli run list`, `/doctor`, `/status`. Arguments are quoted as words and passed directly to Yylva. |

The execution question comes from `yylva run start --interactive`. It
covers the displayed plan generation in isolated worktrees. Review,
apply, undo, individual tool requests and changed plans have their own
checks. The CLI runs in the selected local folder. Profile installation
and migration commands stay outside the prompt.

## Keyboard review

The title shows how many open items need you. Press **F2–F7** from
chat or **1–6** on the dashboard. Esc steps back, `r` refreshes and `q`
leaves the dashboard application.

| Key | View | What to do |
|---|---|---|
| F2 / 1 | Runs | Enter opens a waiting plan when available, otherwise the graph. Tab or ← / → cycles through graph, plan and checks. `a` opens the plan, then offers approval. `p` pauses, `u` resumes and `c` cancels. `v` opens reviews. |
| F3 / 2 | Inbox | Enter follows the item. `a` acknowledges, `s` snoozes and `x` resolves after confirmation. |
| F4 / 3 | Usage | Scroll provider totals. |
| F5 / 4 | Sessions | Enter returns to chat on the selected session. A draft prevents accidental switches. |
| F6 / 5 | Git | Use `/` to filter, arrows to select a file, Tab to switch pane, `t` to hide the tree and `m` to switch working, staged and all changes. `s` offers to stage a selected file. |
| F7 / 6 | Ratchet | Read recent Rozenregen runs and approvals when the scoped bridge is configured. `d` switches views. |

In a review, Enter inspects a snapshot and `n` requests a new one.
Select a file, Tab to the numbered diff and move to a row for a line
comment. `m` composes feedback and `c` reads comments. `a` approves,
`x` requests changes, `d` declines, **Shift+A** applies an approved
tree and `u` undoes it. Enter confirms the pending decision. Esc backs
out. Old and new line numbers stay fixed during horizontal scrolling.
Below 90 columns the file tree and diff take turns using the full width.

## Desktop integration

The launcher reads `xdg-terminals.list` and uses a supported terminal on
PATH. It passes the absolute matching CLI and `tui` as separate arguments.
Foot, kitty and Alacritty use `yylva-terminal`. Ghostty requires a dotted
GTK application ID and uses `org.omarchy.yylva-terminal`. The existing
production theme hook scopes the two-pixel Hyprland rule to these classes
and `yylva`. It leaves unrelated terminals alone. The development profile
does not install a production compositor rule.

In a dedicated Foot window the launcher sets the default foreground,
background and cursor through [Foot's control sequences](https://man.archlinux.org/man/foot-ctlseqs.7.en).
That keeps the emulator padding opaque black under a colored or transparent
theme. It preserves font and key settings. Ordinary terminals keep their own
palette and margins.

The [test guide](../TESTING.md) covers the isolated checks. Verify actual
window classes, the focused and unfocused rim, the tray, key bindings and
clipboard on the intended desktop before relying on this build. Offscreen
Qt and virtual terminal evidence cannot establish those details.
