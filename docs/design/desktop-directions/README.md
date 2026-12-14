# Desktop layout studies

The selected flow opens **A · Inbox**, inspects a run in **C · Cockpit**
and uses **A · Review** for the full-width numbered patch with a file
tree on the right. **B · Board** shows the task graph as a reference.
These static studies use the owner's Qt desktop as a visual reference.
They illustrate the intended layout and interaction order.

The [benchmark](../../benchmark/2026-12-agent-control-planes.md) compares
twelve products. The comparison below uses the same fictional data in
every view. Run 184 routes waiting runs to the inbox. Three contributors
touch five files in an example Rozenregen checkout. The timestamps,
provider assignments, tree `7ac81bf`, 48 tests and changes are illustrative.
They say nothing about a live account, a connected device or an approved
change. The production installation stays untouched.

## See all 18 studies

Use a local copy of [index.html](index.html) with its neighboring files,
or make one portable file with Node from the repository root.

```sh
node docs/design/desktop-directions/bundle.mjs > /tmp/yylva-desktop-options.html
```

Open the saved file in a browser with JavaScript enabled. The controls
outside the green rim switch views. The controls inside the rim are
static. No account, network, web server or agent is required.

| Keys | Selection |
|---|---|
| A, B, C | Inbox, Board, Cockpit |
| 1, 2, 3 | Home, run detail, review |
| W, N | 1280 × 800 desktop or 420 × 800 side panel |
| F | Follow the selected flow at the current width |
| Left or Right | Previous or next study, including both widths |
| Z | Toggle actual size and fit |

Press **F** or choose **Flow** to go from the Inbox to the run, then to
review and back to the Inbox. From any alternative, **F** returns to the
Inbox. Press **N** to follow the same flow at 420 pixels.
The file remembers the selection in its address fragment, for
example `#c/run/narrow`. Append `?raw#a/review/wide` to the file name to
capture a single unscaled frame without the comparison controls.

## What to compare

| Direction | Home | Run | Review | Cost |
|---|---|---|---|---|
| **A · Inbox** | Find the two runs waiting on you. See the reason beside each title. | Read the sequence of decisions, work and checks. | Keep a wide numbered diff beside a searchable tree. | More navigation to inspect several agents in parallel. |
| **B · Board** | Compare waiting, working and finished runs in lanes. | Trace three independent tasks into the combined tree. | Select a contributor while keeping totals for the full change. | Fewer runs fit vertically. The narrow view needs a lane switcher. |
| **C · Cockpit** | Track updates across projects. | Keep the run list, live timeline and diff visible together. | Retain run history beside the code. | Less room for long lines. The narrow view separates the panes into tabs. |

Use the screens to find the older request for input, the owner of
`inbox.ts` and the tree under review. On the narrow layout, note what
needs another tap. These studies can reveal missing context. They cannot
establish a latency, keyboard or accessibility result for the real app.

## Visual reference

All studies use JetBrains Mono on graphite surfaces, square corners and
flat controls. Body text is 13–14 px. Bright green marks the two-pixel
rim, the Algiz in the toolbar and tray, the active row and the primary
action. Provider marks stay monochrome beside their runs. The toolbar
has no dedicated Antigravity button. The moving forest belongs in the
black-and-white terminal.

| Role | Color |
|---|---|
| Window | `#111314` |
| Pane | `#191b1c` |
| Border | `#38423e` |
| Selection | `#183527` |
| Accent | `#5eea8c` |

Deletions have a minus sign and a strike. Additions have a plus sign
and a green background. Approval records a review decision. Apply
remains a separate operation.

## Reproduce the design check

With Node, Playwright and Chromium available for development, run the
following command. Set `CHROMIUM` to the browser executable if Playwright
does not supply one. These tools are optional for the document and stay
outside the product and installer.

```sh
node docs/design/desktop-directions/check.cjs
```

The [test](check.cjs) renders the bundled HTML from memory, rejects extra
requests, visits all 18 states, checks frame bounds and styling, counts
diff rows and files, and exercises the selected flow, keyboard controls,
zoom and small viewports. The HTML includes local notices. Its content
policy allows only the bundled scripts by hash, local or inline fonts,
CSS and inline images.

## Artwork and licenses

- The Algiz follows [the QML geometry](../../../apps/desktop/AlgizRune.qml).
  Three provider marks use [existing app artwork](../../../apps/agents/assets)
  recolored with `currentColor`.
- [JetBrains Mono](https://www.npmjs.com/package/@fontsource-variable/jetbrains-mono/v/5.3.1)
  uses the Latin variable WOFF2 file from Fontsource 5.3.1.
  [JetBrains Mono license](assets/jetbrains-mono-LICENSE.txt).
- [Lucide Static 1.91.0](https://www.npmjs.com/package/lucide-static/v/1.91.0)
  supplies the line icon paths in [icons.js](icons.js). The
  [notices](assets/lucide-static-LICENSE.txt) include the ISC license
  and the MIT terms for Feather-derived artwork.
