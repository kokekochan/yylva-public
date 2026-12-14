// Optional, offline. All helpers get a new environment without an inherited
// compositor socket, X server, desktop bus, service discovery or provider keys.
import assert from 'node:assert/strict'
import { execFileSync, spawn } from 'node:child_process'
import { randomBytes } from 'node:crypto'
import { once } from 'node:events'
import { existsSync, mkdirSync, mkdtempSync, readdirSync, rmSync, writeFileSync } from 'node:fs'
import { createServer } from 'node:http'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'
import { setTimeout as delay } from 'node:timers/promises'

const mode = process.argv[2]
const desktops = { foot: 'foot.desktop', kitty: 'kitty.desktop', alacritty: 'Alacritty.desktop' }
assert(mode === 'x11' || Object.hasOwn(desktops, mode), 'Choose foot, kitty, alacritty or x11')
const bin = resolve(process.env.CARGO_TARGET_DIR || 'target', 'debug')
const root = mkdtempSync(join(tmpdir(), 'yl-'))
const home = join(root, 'home')
const runtime = join(root, 'run')
const config = join(root, 'config')
const env = {
  PATH: process.env.PATH, LANG: 'C.UTF-8', HOME: home, TMPDIR: root,
  XDG_RUNTIME_DIR: runtime, XDG_CONFIG_HOME: config, XDG_CACHE_HOME: join(root, 'cache'),
  XDG_STATE_HOME: join(root, 'state'), XDG_DATA_HOME: join(root, 'data'),
  YYLVA_BACKEND: 'opencode', OPENCODE_SERVICE_FILE: join(root, 'fixture.json'),
  YYLVA_NO_AUTOSTART: '1', YYLVA_SUPERVISE_OPENCODE: '0'
}
const image = Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jRfoAAAAASUVORK5CYII=', 'base64')
const prompt = 'Which color is the rim?'
const children = []
const errors = []
const creates = []
const turns = []
const server = createServer(async (req, res) => {
  const route = req.url.split('?')[0]
  let body = ''
  for await (const chunk of req) body += chunk
  const reply = data => {
    res.setHeader('Content-Type', 'application/json')
    res.end(JSON.stringify({ data }))
  }
  if (req.method === 'POST' && route === '/api/session') {
    creates.push(JSON.parse(body))
    reply({ id: 'session-a' })
  } else if (req.method === 'POST' && route === '/api/session/session-a/prompt') {
    turns.push(JSON.parse(body))
    reply({ id: 'message-a' })
  } else if (req.method === 'GET' && route === '/api/session/session-a/message') {
    reply([{ type: 'assistant', id: 'message-b', text: 'Fixture received the PNG', createdAt: 2 },
      { type: 'user', id: 'message-a', text: prompt, createdAt: 1 }])
  } else {
    errors.push('Unexpected fixture route ' + route)
    res.writeHead(404).end()
  }
})

function run(file, args, options) {
  return execFileSync(file, args, { env, cwd: home, timeout: 5000, maxBuffer: 4 << 20, ...options })
}
function start(file, args = [], stdio = 'ignore') {
  const child = spawn(file, args, { cwd: home, env, stdio })
  child.on('error', e => errors.push(e.message))
  child.stdin?.on('error', e => errors.push(e.message))
  children.push(child)
  return child
}
async function until(check, label) {
  const deadline = Date.now() + 6000
  do {
    assert.deepEqual(errors, [])
    const value = check()
    if (value) return value
    await delay(50)
  } while (Date.now() < deadline)
  assert.fail('Timed out waiting for ' + label)
}
async function ownClipboard(file, args, reader, readArgs) {
  const child = start(file, args, ['pipe', 'ignore', 'ignore'])
  child.stdin.end(image)
  // The display socket can exist before the selection is available.
  const data = await until(() => {
    assert(child.exitCode === null && child.signalCode === null, file + ' exited before owning the clipboard')
    try {
      return run(reader, readArgs, { stdio: ['ignore', 'pipe', 'pipe'] })
    } catch (error) {
      if (error.status !== 1) throw error
      return false
    }
  }, file + ' to offer the test PNG')
  assert.deepEqual(data, image)
}
function noWrites() {
  assert.equal(creates.length + turns.length, 0, 'paste submitted before Enter')
}

function checkPixels(forest) {
  const raw = run('grim', ['-o', 'HEADLESS-1', '-t', 'ppm', '-'])
  const header = /^P6\s+1050\s+640\s+255\s/.exec(raw.toString('ascii', 0, 32))
  assert(header, 'expected 1050 × 640 RGB capture')
  const rgb = raw.subarray(header[0].length)
  assert.equal(rgb.length, 1050 * 640 * 3)
  let bright = 0, mark = 0, markLeft = 1050, markRight = 0
  let left = 1050, right = 0, top = 640, bottom = 0, mint = 0
  const rune = []
  for (let i = 0; i < rgb.length; i += 3) {
    const x = i / 3 % 1050, y = Math.floor(i / 3 / 1050)
    const r = rgb[i], g = rgb[i + 1], b = rgb[i + 2]
    if (x < 2 || y < 2 || x >= 1048 || y >= 638) {
      if (r !== 94 || g !== 234 || b !== 140) assert.fail(`non-green border at ${x},${y}`)
    } else {
      if (r !== g || g !== b) {
        // Antialiased edges blend mint into black. The only colored
        // content is one header glyph and the mark between the trees.
        if (g < b || b < r) assert.fail(`unexpected color at ${x},${y}`)
        if (x < 96 && y < 64) {
          mark++
          markLeft = Math.min(markLeft, x)
          markRight = Math.max(markRight, x)
        } else {
          if (!forest || x < 320 || x >= 730 || y < 64 || y >= 460)
            assert.fail(`colored content at ${x},${y}`)
          if (Math.abs(r - 94) + Math.abs(g - 234) + Math.abs(b - 140) <= 6) mint++
          left = Math.min(left, x)
          right = Math.max(right, x)
          top = Math.min(top, y)
          bottom = Math.max(bottom, y)
          rune.push([x, y])
        }
      }
      if (r > 220) bright++
    }
  }
  assert(bright > 100, 'no visible text')
  assert(mark > 0 && mark < 512 && markRight - markLeft < 24, 'expected one green header rune')
  if (!forest) return
  assert(mint > 1000 && right - left > 100 && bottom - top > 90, 'expected a large mint Algiz')
  assert(Math.abs((left + right) / 2 - 525) < 24, 'Algiz is off center')
  // Check the silhouette independently of emulator cell size. Outside
  // the stem, the color must follow one of the two diagonal arms.
  let stem = 0, west = 0, east = 0
  for (const [x, y] of rune) {
    const dx = (x - left) / (right - left) - 0.5
    const dy = (y - top) / (bottom - top)
    if (Math.abs(dx) <= 0.13) {
      if (dy > 0.75) stem++
    } else {
      assert(Math.abs(Math.abs(dx) + dy - 0.5) <= 0.24, `stray color at ${x},${y}`)
      if (dx < -0.3) west++
      if (dx > 0.3) east++
    }
  }
  assert(stem > 100 && west > 100 && east > 100, 'Algiz needs both arms and a trunk')
}

async function wayland() {
  // Sway supplies a stand-in for the class rule. No host configuration is loaded.
  Object.assign(env, {
    WLR_BACKENDS: 'headless', WLR_HEADLESS_OUTPUTS: '1', WLR_RENDERER: 'pixman',
    WLR_LIBINPUT_NO_DEVICES: '1', LIBGL_ALWAYS_SOFTWARE: '1'
  })
  writeFileSync(join(config, 'xdg-terminals.list'), desktops[mode] + '\n')
  const version = mode === 'foot' ? run('foot', ['--version']).toString().match(/(\d+)\.(\d+)/) : null
  const colors = version && (+version[1] > 1 || +version[2] >= 26) ? 'colors-dark' : 'colors'
  const themes = {
    foot: ['foot.ini', `pad=8x6\n[${colors}]\nbackground=300000\nforeground=ff2020\nalpha=0.76\n`],
    kitty: ['kitty.conf', 'foreground #ff2020\nbackground #300000\nbackground_opacity 0.7\nwindow_padding_width 8\nlinux_display_server wayland\n'],
    alacritty: ['alacritty.toml', '[window]\npadding={x=8,y=8}\nopacity=0.75\n[colors.primary]\nforeground="#ff2020"\nbackground="#300000"\n']
  }
  mkdirSync(join(config, mode))
  writeFileSync(join(config, mode, themes[mode][0]), themes[mode][1])
  const file = join(root, 'sway.conf')
  writeFileSync(file, `xwayland disable
output HEADLESS-1 mode 1050x640
seat seat0 fallback true
default_border none
client.focused #5eea8c #5eea8c #0f0f0f #5eea8c #5eea8c
for_window [app_id="^yylva-terminal$"] border pixel 2
`)
  start('sway', ['-c', file])
  const socket = pattern => until(() => readdirSync(runtime).find(name => pattern.test(name)), 'private display')
  env.SWAYSOCK = join(runtime, await socket(/^sway-ipc.*\.sock$/))
  env.WAYLAND_DISPLAY = await socket(/^wayland-\d+$/)
  await ownClipboard('wl-copy', ['--foreground', '--type', 'image/png'],
    'wl-paste', ['--no-newline', '--type', 'image/png'])
  const cli = start(join(bin, 'yylva'), ['terminal'])
  const nodes = n => [n, ...n.nodes.flatMap(nodes)]
  // The emulator can have focus while it is still starting its child.
  // Wait for the title the TUI sets after it has taken over the terminal.
  await until(() => nodes(JSON.parse(run('swaymsg', ['-r', '-t', 'get_tree'])))
    .some(n => n.pid === cli.pid && n.app_id === 'yylva-terminal' && n.focused &&
      n.current_border_width === 2 && n.name === 'yylva_'),
  'ready Yylva terminal with a two-pixel border')
  await delay(350)
  const type = (...keys) => run('wtype', ['-s', '150', '-d', '25', ...keys, '-s', '120'])
  type('-M', 'ctrl', '-k', 'v', '-m', 'ctrl', '-s', '400', prompt)
  checkPixels(true)
  noWrites()
  type('-k', 'Return')
}

async function x11() {
  // Start a private X server with an ephemeral cookie and no TCP listener.
  // Read the newly allocated display number from Xvfb itself.
  env.XAUTHORITY = join(root, 'Xauthority')
  writeFileSync(env.XAUTHORITY, '', { mode: 0o600 })
  const cookie = randomBytes(16).toString('hex')
  const authorize = display => run('xauth', ['-f', env.XAUTHORITY], { input: `add ${display} . ${cookie}\n` })
  authorize(':7700')
  const x = start('Xvfb', ['-displayfd', '3', '-auth', env.XAUTHORITY, '-nolisten', 'tcp'],
    ['ignore', 'ignore', 'ignore', 'pipe'])
  let id = ''
  x.stdio[3].on('data', b => { id += b })
  await until(() => /^\d+\n$/.test(id), 'private X display')
  env.DISPLAY = ':' + id.trim()
  authorize(env.DISPLAY)
  assert.equal(x.exitCode, null)
  await ownClipboard('xclip', ['-selection', 'clipboard', '-in', '-target', 'image/png', '-quiet'],
    'xclip', ['-selection', 'clipboard', '-out', '-target', 'image/png'])
  env.TERM = 'xterm-256color'
  env.CLI = join(bin, 'yylva')
  const cli = start('script', ['-qec', 'stty cols 100 rows 33; exec "$CLI" tui', '/dev/null'], 'pipe')
  let output = ''
  cli.stdout.on('data', b => { output += b })
  await until(() => output.includes('Ask Yylva'), 'TUI launch')
  cli.stdin.write('\x16')
  await until(() => output.includes('clipboard.png'), 'clipboard attachment')
  cli.stdin.write(`\x1b[200~${prompt}\x1b[201~`)
  await delay(250)
  noWrites()
  cli.stdin.write('\r')
}

try {
  for (const dir of [runtime, home, config]) mkdirSync(dir, { mode: 0o700 })
  server.listen(0, '127.0.0.1')
  await once(server, 'listening')
  writeFileSync(env.OPENCODE_SERVICE_FILE, JSON.stringify({
    url: 'http://127.0.0.1:' + server.address().port, password: 'fixture'
  }), { mode: 0o600 })
  start(join(bin, 'yylva-d'))
  await until(() => existsSync(join(runtime, 'yylva/daemon.json')), 'private daemon')
  if (mode === 'x11') await x11()
  else await wayland()
  await until(() => turns.length, 'image delivery')
  await delay(300)
  if (mode !== 'x11') checkPixels(false)
  assert.deepEqual(errors, [])
  assert.equal(creates.length, 1)
  assert.equal(creates[0].agent, 'plan')
  assert.equal(creates[0].location.directory, home)
  assert.equal(creates[0].permissions[0].effect, 'deny')
  assert.deepEqual(turns, [{ text: prompt, files: [{
    name: 'clipboard.png', source: { type: 'inline' }, uri: 'data:image/png;base64,' + image.toString('base64')
  }] }])
  console.log(mode, 'passed with one local Plan, one prompt and the exact clipboard PNG')
} finally {
  const alive = child => child.exitCode === null && child.signalCode === null
  for (const child of children.reverse()) if (alive(child)) child.kill()
  server.closeAllConnections()
  server.close()
  await delay(300)
  for (const child of children) if (alive(child)) child.kill('SIGKILL')
  rmSync(root, { recursive: true, force: true })
}
