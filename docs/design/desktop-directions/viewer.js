// Only the outer comparison controls are interactive. The inner views are inert.
const directions = ['a', 'b', 'c'];
const views = ['home', 'run', 'review'];
const sizes = ['wide', 'narrow'];
const flow = { home: 'a', run: 'c', review: 'a' };
const names = { home: 'Inbox', run: 'Run', review: 'Review' };
const labels = { a: 'A · Inbox', b: 'B · Board', c: 'C · Cockpit' };
const descriptions = {
  a: [
    'See which runs need your attention and what each one needs.',
    'Follow the sequence from an approved plan to a reviewable tree.',
    'Read the patch beside its file tree. Approval and apply are separate.',
  ],
  b: [
    'Scan waiting, active and finished runs by lane.',
    'See which tasks can run together and where their changes meet.',
    'Review one contributor’s files at a time and check the combined result.',
  ],
  c: [
    'Keep the run list, recent activity and supporting evidence together.',
    'Inspect the selected run and its patch without leaving the timeline.',
    'Keep the run context visible while you inspect the code.',
  ],
};
const raw = new URLSearchParams(location.search).has('raw');
const byId = id => document.getElementById(id);
const canvas = byId('canvas');
const controls = Array.from(document.querySelectorAll('#viewer .switch button'));
let actualSize = false;
let current;

function readStudy() {
  const [d, v, s] = location.hash.slice(1).split('/');
  return {
    direction: directions.includes(d) ? d : 'a',
    view: views.includes(v) ? v : 'home',
    size: sizes.includes(s) ? s : (innerWidth < 620 ? 'narrow' : 'wide'),
  };
}
function go(changes) {
  // Hash changes are delivered asynchronously. The next key must see this choice immediately.
  current = { ...current, ...changes };
  const { direction, view, size } = current;
  location.hash = [direction, view, size].join('/');
}
function position() {
  return directions.indexOf(current.direction) * 6 + views.indexOf(current.view) * 2
    + sizes.indexOf(current.size);
}
function step(n) {
  const i = (position() + n + 18) % 18;
  go({ direction: directions[Math.floor(i / 6)], view: views[Math.floor(i / 2) % 3], size: sizes[i % 2] });
}

function nextInFlow() {
  const { direction, view } = current;
  if (flow[view] !== direction) return 'home';
  return views[(views.indexOf(view) + 1) % views.length];
}
function followFlow() {
  const view = nextInFlow();
  go({ view, direction: flow[view] });
}

function resize() {
  const stage = byId('stage');
  const width = current.size === 'wide' ? 1280 : 420;
  const pad = parseFloat(getComputedStyle(stage).paddingLeft) * 2;
  const fit = Math.min(1, (stage.clientWidth - pad) / width, (stage.clientHeight - pad) / 800);
  const factor = raw || actualSize ? 1 : Math.max(0, fit);
  canvas.style.width = width * factor + 'px';
  canvas.style.height = 800 * factor + 'px';
  canvas.firstElementChild.style.transform = `scale(${factor})`;
  stage.scrollTo(0, 0);
}
function show() {
  current = readStudy();
  const { direction, view, size } = current;
  const index = views.indexOf(view);
  canvas.innerHTML = draw(direction, view, size === 'narrow');
  for (const button of controls) {
    const property = Object.keys(button.dataset)[0];
    button.setAttribute('aria-pressed', String(current[property] === button.dataset[property]));
  }
  byId('count').textContent = String(position() + 1).padStart(2, '0') + ' / 18';
  byId('flow').textContent = 'Flow → ' + names[nextInFlow()];
  const label = labels[direction] + ' · ' + ['Home', 'Run', 'Review'][index];
  document.title = label + ' · yylva_';
  const status = flow[view] === direction ? 'Selected' : 'Alternative';
  byId('caption').innerHTML = `<b>${label} · ${size === 'wide' ? 1280 : 420} × 800</b>
    <span>${status}</span><span class="description">${descriptions[direction][index]}</span>`;
  resize();
}
function toggleZoom() {
  actualSize = !actualSize;
  byId('zoom').setAttribute('aria-pressed', String(actualSize));
  byId('zoom').textContent = actualSize ? 'Fit view' : 'Actual size';
  resize();
}
document.body.classList.toggle('raw', raw);
for (const button of controls) button.onclick = () => go(button.dataset);
byId('prev').onclick = () => step(-1);
byId('next').onclick = () => step(1);
byId('flow').onclick = followFlow;
byId('zoom').onclick = toggleZoom;
window.addEventListener('keydown', e => {
  if (e.ctrlKey || e.altKey || e.metaKey || raw) return;
  const k = e.key.toLowerCase();
  if (directions.includes(k)) go({ direction: k });
  else if (['1', '2', '3'].includes(k)) go({ view: views[Number(k) - 1] });
  else if (k === 'w' || k === 'n') go({ size: k === 'w' ? 'wide' : 'narrow' });
  else if (k === 'arrowright' || k === 'arrowleft') step(k === 'arrowright' ? 1 : -1);
  else if (k === 'f') followFlow();
  else if (k === 'z') toggleZoom();
  else return;
  e.preventDefault();
});
window.addEventListener('hashchange', show);
window.addEventListener('resize', resize);
show();
