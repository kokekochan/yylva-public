// Optional documentation test. Playwright is a development prerequisite only.
const { strict: assert } = require('node:assert');
const { execFileSync } = require('node:child_process');
const { chromium } = require('playwright');

async function check(browser) {
  const html = execFileSync(process.execPath, [require.resolve('./bundle.mjs')]);
  const errors = [];
  const page = await browser.newPage();
  page.on('pageerror', e => errors.push(e.message));
  page.on('console', msg => { if (msg.type() === 'error') errors.push(msg.text()); });

  // Fulfil the top-level navigation from memory. There is no HTTP listener.
  const url = 'http://127.0.0.1/index.html';
  await page.route('**/*', route => {
    if (route.request().url() === url) {
      return route.fulfill({ body: html, contentType: 'text/html; charset=utf-8' });
    }
    errors.push('Unexpected request ' + route.request().url());
    return route.abort();
  });
  await page.goto(url + '#a/home/wide');
  await page.evaluate(() => document.fonts.ready);
  await page.setViewportSize({ width: 1500, height: 1010 });
  const frames = new Set();
  for (let i = 0; i < 18; i++) {
    const frame = await page.locator('.app').getAttribute('class');
    assert(!frames.has(frame), 'repeated view ' + frame);
    frames.add(frame);
    const narrow = frame.includes('narrow');
    const issues = await page.evaluate(width => {
      const app = document.querySelector('.app');
      const bounds = app.getBoundingClientRect();
      const problems = [];
      if (bounds.width !== width || bounds.height !== 800) problems.push('wrong frame size');
      if (!app.inert || app.querySelector('button, a, input')) problems.push('active mock control');
      for (const el of app.querySelectorAll('div, span, h1, h2, h3, h4, p, code, kbd, time')) {
        const b = el.getBoundingClientRect();
        if (b.x < bounds.x || b.y < bounds.y || b.right > bounds.right || b.bottom > bounds.bottom
          || (el.clientHeight && el.scrollHeight > el.clientHeight + 2)
          || (el.clientWidth && el.scrollWidth > el.clientWidth + 2)) {
          problems.push('overflow in ' + el.className);
        }
      }
      const face = Array.from(document.fonts).find(f => f.family === 'Mono');
      if (face?.status !== 'loaded' || !getComputedStyle(app).fontFamily.startsWith('Mono')) {
        problems.push('missing bundled monospace font');
      }
      const green = 'rgb(94, 234, 140)';
      if (getComputedStyle(app).borderTop !== '2px solid ' + green
          || getComputedStyle(app.querySelector('.tray .rune')).color !== green) {
        problems.push('wrong rim or tray accent');
      }
      if (app.querySelector('.wood, .topbar .mark')
          || Array.from(app.querySelectorAll('.btn')).some(el =>
            /antigravity/i.test(el.textContent) || getComputedStyle(el).borderRadius !== '0px')) {
        problems.push('unexpected artwork, provider button or rounded control');
      }
      return problems;
    }, narrow ? 420 : 1280);
    assert.deepEqual(issues, [], frame);
    if (frame.includes('page-review')) {
      assert.equal(await page.locator('.review .line').count(), 19);
      assert.equal(await page.locator('.modified').count(), narrow ? 0 : 5);
      assert.match(await page.locator('.review').textContent(), /7ac81bf/);
    }
    await page.keyboard.press('ArrowRight');
    await page.waitForFunction(last => document.querySelector('.app').className !== last, frame);
  }
  assert.equal(page.url(), url + '#a/home/wide');
  for (const size of ['wide', 'narrow']) {
    await page.locator('[data-size=' + size + ']').click();
    for (const path of ['c/run', 'a/review', 'a/home']) {
      if (size === 'wide') await page.keyboard.press('f');
      else await page.locator('#flow').click();
      const [direction, view] = path.split('/');
      await page.locator('.option-' + direction + '.page-' + view + '.' + size).waitFor();
      assert.equal(page.url(), url + '#' + path + '/' + size);
      assert.match(await page.locator('#caption').textContent(), /Selected/);
    }
  }
  for (const width of [320, 420, 640, 920, 1030, 1280]) {
    await page.setViewportSize({ width, height: 800 });
    await page.evaluate(() => new Promise(resolve => requestAnimationFrame(resolve)));
    const fits = await page.evaluate(() =>
      ['viewer', 'stage', 'notes'].every(id => {
        const el = document.getElementById(id);
        return el.scrollWidth <= el.clientWidth + 1 && el.scrollHeight <= el.clientHeight + 1;
      }));
    assert(fits, 'viewer clipped at ' + width);
  }
  await page.setViewportSize({ width: 390, height: 800 });
  // Dispatch in one turn so this always exercises the interval before hashchange.
  await page.evaluate(() => {
    for (const key of ['c', '2', 'n']) window.dispatchEvent(new KeyboardEvent('keydown', { key }));
  });
  await page.locator('.option-c.page-run.narrow').waitFor();
  assert.equal(page.url(), url + '#c/run/narrow');
  await page.locator('#zoom').click();
  assert.equal(await page.locator('#zoom').getAttribute('aria-pressed'), 'true');
  await page.locator('[data-direction=b]').click();
  await page.locator('.option-b.page-run.narrow').waitFor();
  assert.match(await page.locator('#caption').textContent(), /Alternative/);
  await page.keyboard.press('f');
  await page.locator('.option-a.page-home.narrow').waitFor();
  assert.deepEqual(errors, []);
  console.log('18 static views, chosen layouts, file review, offline loading and navigation passed.');
}

(async () => {
  const browser = await chromium.launch({ executablePath: process.env.CHROMIUM || undefined });
  try { await check(browser); }
  finally { await browser.close(); }
})().catch(e => { console.error(e); process.exitCode = 1; });
