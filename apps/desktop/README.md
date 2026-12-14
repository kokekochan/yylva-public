# yylva_ desktop

The desktop and tray use Quickshell with Qt 6.7 or later. QtCore supplies
the generic state directory when the launcher has no runtime or state
directory. The launcher and the Rust daemon use the same discovery path.

## Shared client

The desktop and Agents import [one QML module](../shared/qmldir) through
their relative `shared` links. Edit [YylvaClient.qml](../shared/YylvaClient.qml)
to change daemon discovery, authenticated requests or event streams.
[Api.js](Api.js) adapts existing desktop calls to that client. The daemon
owns execution, approvals, recovery and provider credentials.

[tools/stage-qml](../../tools/stage-qml) uses Git’s tracked files and a
file type allowlist to build the plugin trees. Each host receives the
same module inside its own directory so that its imports stay within the
plugin. The standalone window loads `agents/Panel.qml` from its embedded
copy of the Agents view. The bar can load `yylva.agents` independently.

## Keyboard

Press `Ctrl+Shift+P` for commands. Search by label or type the exact
shortcut in the right column, such as `>theme.yylva-green`, and press
Enter. A leading `>` disables fuzzy matching. If a command needs an
argument, enter it in the second field. Esc backs out one level.

| Where | Keys | Result |
| --- | --- | --- |
| Desktop | Ctrl+N | New chat, also available on the Algiz beside the name |
| Desktop | Alt+Y | Analyze local usage |
| Desktop | Ctrl+1 / Alt+1 | Inbox / all runs |
| Desktop | Ctrl+2 / Ctrl+3 / Ctrl+4 | Chat / Git / Agents |
| Desktop | Ctrl+Shift+O / Ctrl+Alt+T | Set up a run / open the Yylva terminal |
| Desktop | Ctrl+B | Toggle the wide sidebar |
| Inbox | Up, Down, Enter | Select and inspect a run |
| Inbox | Ctrl+F / Alt+P | Filter / preview on a narrow panel |
| Run | Alt+2 / Alt+3 / Alt+4 | Timeline / tasks / plan |
| Run | Alt+A | Request approval after reading the plan |
| Run | Alt+C / Alt+R | Create / open a review |
| Review | Ctrl+F / Alt+T | Filter changed files / toggle the file tree |
| Review | Alt+A / Ctrl+Alt+A / Ctrl+Alt+U | Approve / apply / undo |
| Confirmation | Ctrl+Enter / Esc | Confirm this action / cancel |
| Review or run | Alt+Backspace | Return to the run or inbox |
| Chat | Ctrl+K / Ctrl+E / Ctrl+D | Choose model / effort when available / device |
| Chat | Ctrl+H / Ctrl+R | Search chats / prompt history |
| Chat | Tab | Complete a slash command or file mention |
| Chat | Ctrl+I / Ctrl+Shift+V | Choose an image / attach a clipboard image |

Ctrl+V in the composer tries the clipboard image first and falls back
to normal text paste. Check attachments before sending. Right-click
the tray Algiz or the **%** control to open the [terminal](../../docs/terminal.md).

## Chat, models and appearance

Use [Chat setup](../../docs/chat-profiles.md) or `/setup` to choose a
local default. A fresh chat asks for the repository or uses your current
workspace. In a project, **Plan together** opens a skippable interview.
Use **Ctrl+K** to check the route. An orchestration role lists the
provider beside the model and region. A missing saved model needs an
explicit selection before sending.

The default accent is mint (`#5eea8c`). Choose **System** in Appearance
to use the host palette for controls, the frame, both tray marks and
the application icon. A new dedicated terminal inherits the accent.
An already open terminal keeps its window class. The compositor owns
the outside border.

[Usage advice](../../docs/usage-advisor.md) stays local. The draft action
lets you edit the question and check its destination before sending.

## Optional integrations

Set absolute paths in the launching process. Relative paths are ignored.
By default the terminal tiler and quote collection are disabled.

| Variable | Local input |
| --- | --- |
| `YYLVA_STATE_DIR`, `YYLVA_CONFIG_DIR` | Override the desktop's XDG state and config directories |
| `YYLVA_TERMINAL_TILER` | Trusted executable. New terminal runs it with no arguments. Retile passes `--only`. |
| `YYLVA_QUOTE_FILE` | JSON `quotes` array with `id`, `tr.en`, `zh`, `source.en` and `source.year` |
| `YYLVA_QUOTE_BOOK` | JSON `chapters` array with `n`, `title` and `quotes` containing `id`, `text` and `source` |

`/mao` shows a local quotation. With a question and a connected service
it sends the question and matching passages to the selected model.
Offline it copies the closest match to the clipboard.

## Development

Use a development build and its matching wrapper. It selects separate
runtime, state, config, service and plugin names. Only production packages
carry the legacy `bin/oc` and `bin/yylva-app` launchers.
The installer checks the profile against the stage receipt before writing
files. Both the development service and direct development daemon launches
keep OpenCode read-only and leave service supervision off.

```bash
cargo build --workspace --bins --locked
dest=$(tools/install-profile development)
"$dest/bin/yylva" install --profile development
yylva-dev gui
```

Staging alone creates a private directory. The install step writes the
development profile on the desktop machine. Keep live plugins untouched
when editing and testing source changes.

Run the portable boundary and staging checks in a checkout. The Qt suite
also needs Qt Quick Test and the Qt Core, Quick and Controls QML modules.

```bash
bash tests/e2e/boundaries.sh
bash tests/e2e/install-profile.sh
bash tests/e2e/qml.sh
bash tests/e2e/qt-daemon.sh
```
