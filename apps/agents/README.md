# Agents

Open Agents with Ctrl+4 from the [desktop](../desktop/README.md) or
click the green **%** usage widget in the bar. Right-click either the
usage widget or the main Algiz to launch the matching Yylva terminal.
The panel groups subscription accounts, usage limits
and local models. Provider marks use the active accent.

## Keyboard

Ctrl+K lists available actions for the current selection. Use the arrow
keys to move, Enter to activate and Esc to go back. The target stays
with the selected account as data refreshes.

| Keys | Action |
| --- | --- |
| Alt+C / Alt+T | Open Yylva chat / terminal |
| Alt+O / Alt+P | Open OpenCode / choose a coding agent |
| R / Alt+A | Refresh usage / add a subscription or model |
| F2 / Ctrl+Up / Ctrl+Down | Rename / move the selected row |
| Alt+D / Alt+R | Set default / sign in again when offered |
| Alt+M | Show starter prompts when available |

[AgentCommands.js](AgentCommands.js) supplies the shortcuts and
[AgentNavigation.qml](AgentNavigation.qml) maps them to visible actions.
Available actions depend on the provider, account and installed helpers.

## Reading usage

Each ring shows one reported allowance. The text gives the percentage
used and, when available, the count, cap, unit and time until reset.
Model-specific limits have their own rows. Usage over the cap keeps its
actual percentage. An uncapped count has no ring.

A saved report keeps its last reading after the reset time. Press R to
refresh. If the panel has no reports, choose a provider or check
`yylva usage sources`. If a desktop component is missing, use Retry or
read saved reports with `yylva usage list` in a terminal. Substitute
`yylva-dev` for `yylva` when running the development profile.

## Data and verification

[Main.qml](Main.qml) uses the [shared daemon client](../shared/YylvaClient.qml)
and the daemon's usage projection when the capability is available.
The compatibility path can read existing Omarchy usage records under
the XDG state directory and request an external collector. The native
Rust build does not install that collector. Local models and account
actions can also require external tools on the desktop machine.

Run `bash tests/e2e/qml.sh` in the checkout to exercise the packaged panel
with isolated Qt Quick fixtures. [The test](../../tests/qt-desktop/tst_Agents.qml)
checks keyboard navigation, masked input, reordered providers and captured
launch arguments. It never signs into a real account. The retired collector
documentation remains in the Git history of this file.
