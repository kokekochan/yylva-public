// One representative hunk of the first file. Other hunks are outside this view.
const tsIcon = () => '<span class="ts">TS</span>';
const patch = [
  [' ', "import type { Run } from './types';"],
  [' ', ''],
  ['+', 'export function needsYou(run: Run) {'],
  ['+', '  return ('],
  ['+', "    run.state === 'awaiting_approval' ||"],
  ['+', "    run.state === 'review_ready'"],
  ['+', '  );'],
  ['+', '}'],
  ['+', ''],
  [' ', 'export function waiting(runs: Run[]) {'],
  ['-', '  return runs.filter(run => run.blocked);'],
  ['+', '  return runs.filter(needsYou);'],
  [' ', '}'],
  [' ', ''],
  [' ', 'export function next(runs: Run[]) {'],
  ['-', '  return runs[0];'],
  ['+', '  return runs.find(needsYou) ?? runs[0];'],
  [' ', '}'],
  [' ', ''],
];

function highlight(text) {
  // The only input is the literal TypeScript sample above.
  return text.split(/('[^']*'|\b(?:import|type|from|function|return|export|Run|needsYou|waiting|next|filter|find)\b)/g)
    .map((t, i) => {
      if (i % 2 === 0) return t;
      const token = t.startsWith("'") ? 'string' : t === 'Run' ? 'kind'
        : ['needsYou', 'waiting', 'next', 'filter', 'find'].includes(t) ? 'fn' : 'keyword';
      return `<span class="${token}">${t}</span>`;
    }).join('');
}
function hunk(limit = patch.length) {
  let old = 10, next = 10;
  return `<div class="hunk-head"><code>@@ -10,10 +10,17 @@</code>${space}1 of 3 hunks
      ${icon('chevron-up', 14)}${icon('chevron-down', 14)}</div>
    <div class="hunk">${patch.slice(0, limit).map(([sign, code]) => {
      const group = sign === '+' ? 'add' : sign === '-' ? 'del' : 'plain';
      return `<div class="line ${group}">
        <span>${sign === '+' ? '' : old++}</span><span>${sign === '-' ? '' : next++}</span>
        <span>${sign}</span><code>${highlight(code)}</code></div>`;
    }).join('')}</div>`;
}
function fileCaption(short = false) {
  return `<div class="file-caption row">
    ${tsIcon()}<div class="mono">${short ? '' : '<span class="dim">src/manager/</span>'}<b>inbox.ts</b></div>
    ${space}${numerals(32, 6)}${icon('copy', 15)}${icon('ellipsis')}
  </div>`;
}

const tree = [
  [0, 'src'], [1, 'manager'], [2, 'inbox.ts', 32, 6], [2, 'queue.ts', 4, 2],
  [1, 'ui'], [2, 'Panel.qml', 18, 4], [0, 'test'],
  [1, 'inbox.test.ts', 21, 2], [1, 'queue.test.ts', 4, 2],
];
function fileTree() {
  return `<div class="file-tree">${tree.map(([level, name, add, del]) => {
    const file = !!add;
    const fileType = name.endsWith('.ts') ? tsIcon() : icon('panels-top-left', 15);
    return `<div class="tree-row level-${level} ${name === 'inbox.ts' ? 'current-file' : ''}">
      ${file ? fileType : icon('chevron-down', 14) + icon('folder-open', 15)}
      <span>${name}</span>${space}
      ${file ? numerals(add, del) + '<span class="modified">M</span>' : ''}</div>`;
  }).join('')}</div>`;
}
function reviewEvidence() {
  return `<div class="review-proof">
    <div class="eyebrow">Verification</div>
    ${evidence(false)}
    <div class="row proof-hash">${icon('git-commit-horizontal', 15)}Review tree ${space}<code>7ac81bf</code></div>
  </div>`;
}
function files(direction) {
  return `<div class="file-list">
    <div class="row"><h3>Changed files</h3>${badge(5)}${space}${icon('list-tree', 17)}</div>
    <div class="search">${icon('search', 15)}Filter files… ${space}${key('/')}</div>
    ${fileTree()}${space}${direction === 'b' ? '' : reviewEvidence()}
  </div>`;
}
function owners(narrow) {
  if (narrow) {
    return `<div class="row selection">${mark('codex', 15)} Routing · 2 files ${icon('chevron-down', 14)}
      ${space}${numerals(36, 8)}</div>`;
  }
  return `<div class="owners">${tasks.map(([p, role, , count, add, del], i) =>
    `<div class="row ${i === 0 ? 'active' : ''}">${mark(p, 16)}<b>${role}</b>
      ${sep}${providers[p]}${space}${count}${numerals(add, del)}</div>`).join('')}</div>`;
}

function reviewRail() {
  return `<div class="review-rail">
    <div class="crumbs row">${icon('arrow-left', 15)}Runs ${icon('chevron-right', 14)} <code>#184</code></div>
    <h3>${title}</h3>
    <div class="row">${mark('codex', 16)}Rozenregen</div>
    <div class="row dim">${branch()}</div>
    <div class="eyebrow">Activity</div>
    ${events.map(([glyph, t, what], i) => `<div class="rail-entry ${i === 4 ? 'green' : ''}">
      ${icon(glyph, 15)}<div>${what}<br><time>${t}</time></div></div>`).join('')}
    ${space}${button('Follow up', 'message-square')}
  </div>`;
}
const choices = (narrow) =>
  button('Request changes', 'message-square') + button('Approve review', 'check', true, narrow ? '' : 'A');
function review(direction, narrow) {
  const b = direction === 'b', c = direction === 'c';
  const wideHeader = `<div class="review-head">
    <div class="row">
      ${c ? '' : icon('arrow-left', 18)}
      <h2>${c ? 'Review' : title}</h2><code class="dim">#184</code>
      ${space}${choices(false)}
    </div>
    <div class="row review-sub">
      ${c ? '' : branch() + icon('arrow-right', 13) + '<code>main</code>' + sep}
      5 files ${numerals()}${sep}${icon('circle-check', 14)}48 tests passed ${sep}Tree <code>7ac81bf</code>
      ${space}Approval leaves your checkout unchanged.
    </div>
  </div>`;
  const narrowHeader = `<div class="review-head">
    <div class="row">${icon('arrow-left')}<h2>Review</h2><code class="dim">#184</code>${space}
      5 files ${numerals()}</div>
    ${b ? owners(true) : c ? `<div class="row selection">${icon('list-tree', 15)} Files ${badge(5)} ${icon('chevron-down', 14)} ${space}${flag('48 passed', 'circle-check')}</div>`
      : switcher(['Diff', 'Files ' + badge(5), 'Checks ' + badge(48)], 0)}
  </div>`;
  const note = `<div class="row proof-line">${icon('flask-conical', 15)}<code>inbox.test.ts</code>
    <span>Completed runs stay out of the waiting list.</span>${space}${icon('circle-check', 16)}</div>`;
  return (c && !narrow ? reviewRail() : '') + `<div class="review">
    ${narrow ? narrowHeader : wideHeader}
    ${!narrow && b ? owners(false) : ''}
    <div class="diff-body">
      <div class="diff">
        ${fileCaption()}
        ${hunk()}
        ${space}${narrow || b ? '' : note}
      </div>
      ${narrow ? '' : files(direction)}
    </div>
    ${narrow ? `<div class="narrow-review-actions">
      <div class="row">${icon('shield-check', 14)}Tree <code>7ac81bf</code> ${sep} Apply is a separate step.</div>
      <div class="row">${choices(true)}</div>
    </div>` : ''}
  </div>`;
}
