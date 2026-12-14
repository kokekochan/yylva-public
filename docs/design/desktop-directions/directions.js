// Direction A keeps the attention queue in view until a run opens.
function queue(compact = false) {
  return groups.map((_, g) => groupTitle(g) + runs.filter(r => r.state === g).map(r =>
    `<div class="queue-row ${r.id === 184 ? 'chosen' : ''}">
      ${mark(r.engine, 17)}
      <div class="queue-main"><h4>${r.text}</h4>
        <div class="row">${r.project}${sep}${compact ? r.label : providers[r.engine]}
          ${compact ? '' : sep + '<span class="mono">#' + r.id + '</span>'}</div>
      </div>
      ${space}${compact ? '' : `<span class="queue-label state-${g}">${icon(['circle-dot', 'activity', 'check-check'][g], 14)}${r.label}</span>`}
      <time>${r.age}</time>
    </div>`).join('')).join('');
}
function progress() {
  return `<div class="steps">${['Plan', 'Build', 'Verify', 'Review'].map((s, i) =>
    `<div><span>${i === 3 ? icon('circle-dot', 18) : icon('check', 14)}</span>${s}</div>`).join('')}</div>`;
}
function runFacts() {
  const facts = [
    ['folder', 'Project', 'Rozenregen'],
    ['git-branch', 'Branch', '<span class="mono">feat/inbox</span>'],
    ['git-commit-horizontal', 'Review tree', '<span class="mono">7ac81bf</span>'],
    ['clock', 'Elapsed', '<span class="mono">12m 08s</span>'],
  ];
  return `<div class="facts">${facts.map(([glyph, label, val]) =>
    `<div class="row">${icon(glyph, 15)}${label}${space}${val}</div>`).join('')}</div>`;
}
function evidence(includeFiles = true) {
  return `<div class="evidence">
    ${includeFiles ? `<div class="row">${icon('files')}5 changed files ${space}${numerals()}</div>` : ''}
    <div class="row">${icon('circle-check')}48 tests passed ${space}<time>3.8s</time></div>
    <div class="row">${icon('shield-check')}Base unchanged ${space}<span class="mono">main</span></div>
  </div>`;
}
function detailPanel(isHome) {
  const intro = `<div class="row">${flag()}${space}${icon('expand', 16)}${icon('ellipsis', 18)}</div>
    <h2>${title}</h2>
    <div class="row run-by">${mark('codex', 15)}Codex${sep}<span class="mono">#184</span>${sep}2m ago</div>`;
  const owners = `<div class="eyebrow">Contributors</div>
    <div class="people">${[['codex', 'Routing'], ['claude', 'Panel'], ['agy', 'Tests']].map(([p, t]) =>
      `<div class="row">${mark(p, 16)}${providers[p]}${space}<span class="dim">${t}</span></div>`).join('')}</div>`;
  return `<div class="detail-panel">
    ${isHome ? intro : '<h3>Run details</h3>'}
    ${progress()}
    ${!isHome ? '' : `<p>Runs waiting for approval or review now appear at the top of the inbox. Completed runs stay below active work.</p>`}
    ${runFacts()}
    ${isHome ? '' : owners}
    ${evidence()}
    ${space}
    <div class="panel-actions">
      ${reviewButton()}
      ${isHome ? button('Open run', 'arrow-up-right', false, '↵') : button('Open terminal', 'square-terminal', false, 'T')}
    </div>
  </div>`;
}

const events = [
  ['clipboard-check', '03:58', 'Plan approved', 'Three tasks can run in separate worktrees.'],
  ['git-fork', '03:59', 'Work split across three agents', ''],
  ['git-merge', '04:07', 'Changes combined', 'Five files in the review tree. Your checkout is unchanged.'],
  ['flask-conical', '04:09', '48 tests passed', 'Includes approval, review and completed runs.'],
  ['circle-dot', '04:10', 'Ready for your review', ''],
];
const tasks = [
  ['codex', 'Routing', 'src/manager', '2 files', 36, 8],
  ['claude', 'Panel', 'src/ui', '1 file', 18, 4],
  ['agy', 'Tests', 'test', '2 files', 25, 4],
];
function contributions(narrow) {
  return `<div class="contributions">${tasks.map(([engine, task, path, files, add, del]) =>
    `<div class="row">${mark(engine, 15)}<b>${task}</b>${narrow ? '' : `<code>${path}/</code>`}
      ${space}${files}${numerals(add, del)}</div>`).join('')}</div>`;
}
function timeline(narrow, dense = false) {
  return `<div class="timeline ${dense ? 'dense' : ''}">
    ${events.map(([glyph, t, what, text], i) => `<div class="event">
      <div class="event-icon">${icon(glyph, 15)}</div>
      <div class="event-body"><div class="row"><h4>${what}</h4>${space}<time>${t}</time></div>
        ${i === 1 ? contributions(narrow || dense) : ''}
        ${text && !(dense && i === 2) ? `<p>${text}</p>` : ''}
        ${i === 2 && dense ? `<span class="mono">7ac81bf</span>` : ''}
        ${i === 4 ? `<div class="inline">5 changed files ${numerals()}</div>` : ''}
      </div>
    </div>`).join('')}
  </div>`;
}

function inbox(view, narrow) {
  if (view === 'home') {
    const head = `<div class="row inbox-head"><h1>Inbox</h1>${space}${quickFilter()}</div>`;
    return (narrow ? '' : sidebar(view)) + `<div class="inbox-queue">${head}${queue(narrow)}</div>`
      + (narrow ? '' : detailPanel(true));
  }
  return (narrow ? '' : sidebar(view)) + `<div class="story">
    <div class="row crumbs">${icon('arrow-left', 15)}Inbox${icon('chevron-right', 14)}
      <span class="mono">#184</span>${space}${flag()}</div>
    <h1>${title}</h1>
    ${switcher(['Activity', 'Tasks ' + badge(3), 'Files ' + badge(5)], 0)}
    ${timeline(narrow)}
    ${space}
    ${narrow ? `<div class="row narrow-actions">${button('Follow up', 'message-square')}${reviewButton()}</div>` : composer()}
  </div>` + (narrow ? '' : detailPanel(false));
}

// Direction B makes the owner of each worktree and the join explicit.
function miniGraph() {
  return `<div class="mini-graph row">
    <span>${icon('clipboard-check')}</span>
    <svg width="38" height="46" fill="none" stroke="currentColor" viewBox="0 0 38 46">
      <path d="M0 23H38M37 4H18V42H37"/></svg>
    <div>${tasks.map(([p]) => mark(p, 14)).join('')}</div>
    <svg width="38" height="46" fill="none" stroke="currentColor" viewBox="0 0 38 46">
      <path d="M0 23H38M1 4H20V42H1"/></svg>
    <span>${icon('git-merge')}</span><i></i><span>${icon('flask-conical')}</span><i></i>
    <span class="pending">${icon('scan-eye')}</span>
  </div>`;
}
function card(r) {
  const selected = r.id === 184;
  const progress = [0, 0, 50, 80, 33][runs.indexOf(r)];
  return `<div class="board-card ${selected ? 'chosen' : ''} column-${r.state}">
    <div class="row card-meta">${mark(r.engine, 16)}${r.project}${sep}<span class="mono">#${r.id}</span>${space}<time>${r.age}</time>${icon('ellipsis')}</div>
    <h3>${r.text}</h3>
    <div class="row card-branch">${icon('git-branch', 14)}<span class="mono">${r.branch}</span>
      ${space}${selected ? numerals() : ''}</div>
    ${selected ? miniGraph() : ''}
    ${r.state === 1 ? `<div class="bar"><i style="width:${progress}%"></i></div>` : ''}
    <div class="row card-tail">${icon(['circle-dot', 'activity', 'check-check'][r.state], 15)}${r.label}
      ${space}<span class="dim">${r.step}</span>${r.state === 0 ? icon('arrow-right') : ''}</div>
  </div>`;
}
function lane(group, narrow) {
  const members = runs.filter(r => r.state === group);
  return `<div class="lane">
    ${narrow ? '' : groupTitle(group)}
    ${members.map(card).join('')}
  </div>`;
}
function taskNode(engine, label, detail, extra = '') {
  return `<div class="node ${extra}">
    <div class="row">${marks[engine] ? mark(engine) : icon(engine, 17)}<b>${label}</b>
      ${space}${icon(extra === 'pending' ? 'circle-dot' : 'circle-check', 15)}</div>
    <span>${detail}</span>
  </div>`;
}
function taskGraph(narrow) {
  const actors = tasks.map(([p, role, path], i) =>
    taskNode(p, role, providers[p] + ' · ' + path + '/', i === 0 ? 'selected' : '')).join('');
  const start = taskNode('clipboard-check', 'Plan', 'Approved · 03:58');
  const merge = taskNode('git-merge', 'Combine', '5 files · 7ac81bf');
  const verify = taskNode('flask-conical', 'Verify', '48 passed · 3.8s');
  const finish = taskNode('scan-eye', 'Review', 'Waiting for you', 'pending');
  if (narrow) {
    return `<div class="vertical-map">
      <div class="row">${icon('clipboard-check')}Plan approved${space}<time>03:58</time></div>
      <div class="trunk">${actors}</div>
      <div class="row">${icon('git-merge')}5 files combined${space}<code>7ac81bf</code></div>
      <div class="row">${icon('flask-conical')}48 tests passed${space}<time>04:09</time></div>
      <div class="row green">${icon('circle-dot')}Waiting for your review${space}${numerals()}</div>
    </div>`;
  }
  return `<div class="map">
    <svg class="wires" width="100%" height="100%" viewBox="0 0 1226 330" preserveAspectRatio="none"
        stroke="currentColor" stroke-width="1.5" fill="none">
      <path d="M205 165H1104M236 165V65H514V265H236Z"/>
      <g fill="currentColor" stroke="none">
        <path d="M233 162h6v6h-6zM511 162h6v6h-6zM750 160l6 5-6 5zM986 160l6 5-6 5z"/>
      </g>
    </svg>
    ${start}<div class="nodes">${actors}</div>${merge}${verify}${finish}
  </div>`;
}
function board(view, narrow) {
  if (view === 'home') {
    return `<div class="board">
      <div class="row board-title"><h1>Run board</h1>${badge(7)}${space}
        ${narrow ? '' : button('Group by status', 'columns-3')}${quickFilter()}</div>
      ${narrow ? switcher(groups.map(([label, , n]) => label + badge(n)), 0) : ''}
      <div class="lanes">${(narrow ? [0] : [0, 1, 2]).map(g => lane(g, narrow)).join('')}</div>
    </div>`;
  }
  const selected = `<div class="row task-caption">${mark('codex')}<h3>Routing</h3>${flag('Complete', 'check')}${space}
    ${narrow ? numerals(36, 8) : '<time>03:59 – 04:06</time>'}</div>`;
  return `<div class="board-run">
    <div class="row crumbs">${icon('arrow-left')}Run board${icon('chevron-right', 14)}<code>#184</code>
      ${space}${narrow ? flag() : branch()}</div>
    <div class="row board-run-title"><h1>${title}</h1>${space}${narrow ? '' : reviewButton()}</div>
    ${switcher(['Task graph', 'Activity', 'Files ' + badge(5)], 0)}
    ${taskGraph(narrow)}
    <div class="task-details">
      <div>${selected}<p>Separate runs waiting for approval or review from active and completed work.</p></div>
      ${narrow ? '' : `<div>
        <div class="row"><b>Owned files</b>${space}<code>src/manager/</code></div>
        <div class="row">${tsIcon()} inbox.ts ${space}${numerals(32, 6)}</div>
        <div class="row">${tsIcon()} queue.ts ${space}${numerals(4, 2)}</div>
      </div>
      <div>
        <div class="row"><b>Dependencies</b></div>
        <div class="row">${icon('git-fork')}After plan approval</div>
        <div class="row">${icon('git-merge')}Feeds the combined review</div>
      </div>`}
    </div>
    ${narrow ? space + reviewButton() : ''}
  </div>`;
}

// Direction C keeps other work, the event stream and the patch together.
function runsPane(narrow) {
  const rows = runs.map((r, i) =>
    `<div class="run-short ${!i ? 'chosen' : ''}">
      ${mark(r.engine, 16)}
      <div>
        <div class="row"><code>#${r.id}</code>${r.project}${space}<time>${r.age}</time></div>
        <h4>${r.text}</h4>
        <div class="row phase-${r.state}">${icon(['circle-dot', 'activity', 'check-check'][r.state], 13)}
          ${r.label}${narrow ? space + '<code>' + r.branch + '</code>' : ''}</div>
      </div>
    </div>`).join('');
  return `<div class="runs-pane">
    <div class="row run-count">${narrow ? `<span class="inline">${icon('layers', 15)} All projects ${icon('chevron-down', 14)}</span>` : '<h3>Runs</h3>' + badge(7)}${space}${flag('2 need you', 'inbox')}${icon('list-filter', 17)}</div>
    ${narrow ? '' : `<div class="search">${icon('search', 15)}Find a run…${space}${key('/')}</div>`}
    ${rows}
  </div>`;
}
function feed() {
  const recent = [
    [2, '04:11', 'Editing the file tree', 'Preserving the selected path after a refresh.'],
    [0, '04:10', 'Ready for your review', ''],
    [0, '04:09', 'All checks passed', '48 tests in 3.8s on tree 7ac81bf.'],
    [3, '04:09', 'Testing the session list', 'Checking for messages from other sessions.'],
    [0, '04:07', 'Combined three worktrees', 'No conflicts across five files.'],
    [4, '04:06', 'Planning the usage export', 'Reading the subscription limits.'],
    [1, '04:04', 'Your approval is needed', 'Review the retry plan before editing starts.'],
  ];
  return `<div class="feed">
    <div class="row feed-title"><h2>Activity</h2>${space}<span class="inline green">${icon('radio', 15)}Live</span>${icon('pause', 16)}</div>
    ${switcher(['All runs', 'Needs you ' + badge(2), 'Checks'], 0)}
    ${recent.map(([i, stamp, label, detail], j) => {
      const r = runs[i];
      return `<div class="update ${j === 1 ? 'picked' : ''}">
        <div class="row">${mark(r.engine, 15)}${providers[r.engine]}${sep}<code>#${r.id}</code>
          ${space}<time>${stamp}</time></div>
        <h4>${label}</h4>
        ${j === 1 ? `<div class="row">5 changed files ${numerals()}${space}Open run ${icon('arrow-right', 14)}</div>`
          : `<p>${detail}</p>`}
      </div>`;
    }).join('')}
  </div>`;
}
function focusRun(narrow) {
  return `<div class="focus-run">
    <div class="row crumbs"><code>#184</code>${sep}Rozenregen${space}${flag()}</div>
    <h2>${title}</h2>
    ${narrow ? '' : switcher(['Timeline', 'Tasks ' + badge(3), 'Chat'], 0)}
    ${timeline(narrow, true)}${space}
    ${narrow ? `<div class="row narrow-actions">${button('Follow up', 'message-square')}${reviewButton()}</div>` : composer()}
  </div>`;
}
function patchPane(home) {
  const artifact = `<div class="artifact">
    <div class="row">${icon('flask-conical', 15)}<b>Test report</b>${space}${flag('48 passed', 'check')}</div>
    <div class="row">${icon('git-merge', 15)}<b>Review tree</b>${space}<code>7ac81bf</code></div>
    <div class="row">${icon('file-text', 15)}<b>Run summary</b>${space}<time>04:10</time></div>
  </div>`;
  const header = home ?
    `<div class="row crumbs"><code>#184</code>${sep}Rozenregen${space}${icon('expand', 15)}</div>
      <h2>${title}</h2>`
    : `<div class="row"><h3>Changes</h3>${numerals()}${space}${branch()}${icon('expand', 15)}</div>`;
  return `<div class="patch-pane">
    <div class="patch-head">${header}
      ${switcher(['Diff', 'Files ' + badge(5), 'Artifacts ' + badge(3)], home ? 2 : 0)}
    </div>
    ${home ? artifact : ''}
    ${fileCaption()}${hunk(home ? 13 : patch.length)}
    ${space}
    <div class="row patch-tail">${home ? branch() : flag('48 tests passed', 'circle-check')}${space}${reviewButton()}</div>
  </div>`;
}
function cockpit(view, narrow) {
  const home = view === 'home';
  if (narrow) {
    return `<div class="slim-cockpit">${switcher(['Runs ' + badge(7), 'Timeline', 'Changes ' + badge(5)], home ? 0 : 1)}
      ${home ? runsPane(true) : focusRun(true)}</div>`;
  }
  return runsPane(false) + (home ? feed() : focusRun(false)) + patchPane(home);
}
