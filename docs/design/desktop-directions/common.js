// All samples are local, fictional and fixed. The studies have no action handlers.
const groups = [
  ['Needs you', 'inbox', 2],
  ['Working', 'activity', 3],
  ['Done', 'circle-check', 2],
];
const runs = [
  { id: 184, text: 'Route waiting runs to the inbox', project: 'Rozenregen', engine: 'codex',
    branch: 'feat/inbox', age: '2m', label: 'Review ready', step: '5 files', state: 0 },
  { id: 181, text: 'Retry a disconnected device', project: 'yylva_', engine: 'claude',
    branch: 'fix/reconnect', age: '8m', label: 'Approve plan', step: '3 tasks', state: 0 },
  { id: 186, text: 'Keep the cursor on the selected file', project: 'yylva_', engine: 'agy',
    branch: 'fix/file-focus', age: '1m', label: 'Editing', step: '2 of 4', state: 1 },
  { id: 185, text: 'Group messages by session', project: 'Rozenregen', engine: 'codex',
    branch: 'feat/threads', age: '3m', label: 'Testing', step: '4 of 5', state: 1 },
  { id: 183, text: 'Add an export for weekly usage', project: 'Rozenregen', engine: 'claude',
    branch: 'feat/usage', age: '6m', label: 'Planning', step: '1 of 3', state: 1 },
  { id: 182, text: 'Restore the terminal selection', project: 'yylva_', engine: 'codex',
    branch: 'fix/selection', age: '19m', label: 'Applied', step: '2 files', state: 2 },
  { id: 180, text: 'Compact the session header', project: 'Rozenregen', engine: 'agy',
    branch: 'ui/compact', age: '32m', label: 'Applied', step: '4 files', state: 2 },
];
const providers = { codex: 'Codex', agy: 'Antigravity', claude: 'Claude' };
const title = runs[0].text;
const rune = `<svg viewBox="0 0 24 24" class="rune" fill="none" stroke="currentColor"
  stroke-width="3.12" stroke-linecap="square"><path d="M12 5V19.5M5.5 5.5L12 12 18.5 5.5"/></svg>`;
function icon(name, size = 16) {
  if (!lines[name]) throw new Error('Unknown glyph ' + name);
  return `<svg class="glyph" width="${size}" height="${size}" viewBox="0 0 24 24"
    fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="square"
    stroke-linejoin="miter">${lines[name]}</svg>`;
}
function mark(name, size = 17) {
  return `<span class="mark" style="width:${size}px;height:${size}px">${marks[name]}</span>`;
}
const key = text => `<kbd>${text}</kbd>`;
const space = '<span class="space"></span>';
const dot = '<i class="dot"></i>';
const sep = '<span class="sep">·</span>';
const numerals = (add = 79, del = 16) =>
  `<span class="delta"><b>+${add}</b><span>−${del}</span></span>`;
const flag = (text = 'Review ready', name = 'circle-dot') =>
  `<span class="flag">${icon(name, 14)}${text}</span>`;
const button = (text, glyph = '', solid = false, shortcut = '') =>
  `<span class="btn ${solid ? 'solid' : ''}">${glyph ? icon(glyph) : ''}${text}${shortcut ? key(shortcut) : ''}</span>`;
const quickFilter = () => button('Filter', 'list-filter');
const reviewButton = () => button('Review changes', 'git-pull-request', true, 'R');
const branch = () => `<span class="inline mono">${icon('git-branch', 14)}feat/inbox</span>`;
const badge = n => `<span class="badge">${n}</span>`;

function topbar(narrow) {
  const search = `<span class="search"><b class="green">&gt;</b>Search runs or commands${space}${key('Ctrl+Shift+P')}</span>`;
  const project = `<span class="inline project">All projects ${icon('chevron-down', 14)}</span>`;
  return `<div class="topbar">
    <div class="wordmark">${rune}yylva<span>_</span></div>
    ${narrow ? space + icon('search', 17) : project + '<span>History</span>' + space + search}
    ${button('New run', 'plus', true)}
  </div>`;
}
function statusbar(narrow, view) {
  const help = { home: 'Open run', run: 'Review', review: 'Next file' };
  return `<div class="statusbar">
    <span class="inline">${dot}This device</span>
    ${narrow ? '' : `<span class="inline">${icon('hard-drive', 14)}Local daemon · v10</span>${space}
      <span class="inline">${key('↑ ↓')} Move</span>
      <span class="inline">${key('↵')} ${help[view]}</span>
      <span class="inline">${key('?')} Shortcuts</span>`}
    ${space}<span class="tray inline">${rune}${icon('wifi', 14)}${icon('volume-2', 14)}<span class="mono">04:12</span></span>
  </div>`;
}

function sidebar(view) {
  const links = [
    ['inbox', 'Inbox', 'home', '2'], ['workflow', 'Runs', 'run', '3'],
    ['git-pull-request', 'Changes', 'review'], ['messages-square', 'Chats'],
    ['chart-no-axes-column', 'Usage'],
  ];
  return `<div class="sidebar">
    <div class="eyebrow">Workspace</div>
    ${links.map(([name, label, id, count]) => `<div class="navlink ${view === id ? 'active' : ''}">
      ${icon(name, 16)}${label}${space}${count ? badge(count) : ''}</div>`).join('')}
    <div class="eyebrow inline">Projects${space}${icon('plus', 14)}</div>
    <div class="navlink">${icon('folder')}Rozenregen</div>
    <div class="navlink">${icon('folder')}yylva_</div>
    ${space}
    <div class="navlink">${icon('square-terminal')}Terminal${space}${key('T')}</div>
    <div class="navlink">${icon('settings')}Settings</div>
  </div>`;
}
function switcher(items, selected) {
  return `<div class="tabs">${items.map((t, i) =>
    `<span class="${i === selected ? 'active' : ''}">${t}</span>`).join('')}</div>`;
}
function composer(text = 'Send a follow-up…') {
  return `<div class="composer">
    <div class="row prompt"><b class="green">&gt;</b>${text}${space}${icon('paperclip')}${icon('image')}</div>
    <div class="row">${mark('codex', 15)}Codex ${icon('chevron-down', 14)}
      ${space}${button('Send', '', false, '↵')}</div>
  </div>`;
}
function groupTitle(group) {
  const [name, glyph, count] = groups[group];
  return `<div class="group-name group-${group}">${icon(glyph, 17)}
    ${name} ${badge(count)}${space}${icon('chevron-down', 14)}</div>`;
}
function draw(direction, view, narrow) {
  const content = view === 'review' ? review(direction, narrow)
    : { a: inbox, b: board, c: cockpit }[direction](view, narrow);
  return `<section class="app option-${direction} page-${view} ${narrow ? 'narrow' : 'wide'}" inert>
    ${topbar(narrow)}<div class="content">${content}</div>${statusbar(narrow, view)}
  </section>`;
}
