// Private daemon and CLI processes for the local chat proofs. No inherited
// service discovery, credentials, proxy, shell profile or desktop session.
import assert from 'node:assert/strict'
import { spawn, spawnSync } from 'node:child_process'
import { once } from 'node:events'
import { existsSync, lstatSync, mkdirSync, mkdtempSync, readFileSync, readdirSync,
  realpathSync, rmSync, writeFileSync } from 'node:fs'
import { createServer } from 'node:http'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'
import { setTimeout as delay } from 'node:timers/promises'

export function chatHarness(keys, markers) {
  const bin = resolve(process.env.CARGO_TARGET_DIR || 'target', 'debug')
  const root = mkdtempSync(join(realpathSync(tmpdir()), 'yylva-chat-'))
  const project = join(root, 'chosen project')
  const other = join(root, 'another')
  const env = {
    HOME: join(root, 'home'), TMPDIR: root, LANG: 'C.UTF-8',
    XDG_CONFIG_HOME: join(root, 'config'), XDG_RUNTIME_DIR: join(root, 'runtime'),
    XDG_STATE_HOME: join(root, 'state'), XDG_DATA_HOME: join(root, 'data'),
    XDG_CACHE_HOME: join(root, 'cache'), OPENCODE_SERVICE_FILE: join(root, 'fixture.json'),
    YYLVA_BACKEND: 'none', YYLVA_NO_AUTOSTART: '1', YYLVA_OPENCODE_READ_ONLY: '1',
    YYLVA_SUPERVISE_OPENCODE: '0',
  }
  const runtime = join(env.XDG_RUNTIME_DIR, 'yylva/daemon.json')
  const store = join(env.XDG_CONFIG_HOME, 'yylva/chat-profile.secrets.json')
  const servers = new Map()
  const fixtureErrors = []
  let daemon, info, daemonLog = ''
  for (const dir of [env.HOME, env.XDG_CONFIG_HOME, env.XDG_RUNTIME_DIR, env.XDG_STATE_HOME,
    env.XDG_CACHE_HOME, env.XDG_DATA_HOME, project, other]) mkdirSync(dir, { mode: 0o700 })

  function checkPrivate(text, values = [...keys, ...markers]) {
    for (const marker of values) assert(!text.includes(marker), 'private fixture value escaped its intended boundary')
  }

  function run(args, input) {
    const output = spawnSync(join(bin, 'yylva'), args, {
      cwd: root, env, input, encoding: 'utf8', timeout: 5000,
    })
    // Only the explicit preview returns the contents of AGENTS.md.
    checkPrivate(output.stdout + output.stderr, args[0] === 'chat-profile' && args[1] === 'preview' ? keys : undefined)
    assert.equal(output.status, 0, args[0])
    return output.stdout
  }

  function cli(args, input) {
    return JSON.parse(run(args, input ? JSON.stringify(input) + '\n' : ''))
  }

  // Pass the exact bytes from the desktop Process stub through the real helper.
  function profileLine(action, line) {
    assert(['show', 'preview', 'save'].includes(action))
    return run(['chat-profile', action], line)
  }

  function profile(action, input) {
    const result = cli(['chat-profile', action], input)
    assert.equal(result.ok, true)
    return action === 'preview' ? result.preview : result.profile
  }

  async function listen(handler) {
    const server = createServer(async (req, res) => {
      try {
        await handler(req, res)
      } catch (error) {
        fixtureErrors.push(error.message)
        res.writeHead(500).end()
      }
    })
    server.listen(0, '127.0.0.1')
    await once(server, 'listening')
    const url = 'http://127.0.0.1:' + server.address().port
    servers.set(url, server)
    return url
  }

  function disconnect(url) {
    const server = servers.get(url)
    server.close()
    server.closeAllConnections()
    servers.delete(url)
  }

  function openCode({ url, password }) {
    // A writable service must be one of this harness's own fake listeners.
    assert(servers.has(url) && keys.includes(password))
    writeFileSync(env.OPENCODE_SERVICE_FILE, JSON.stringify({ url, password }), { mode: 0o600 })
    env.YYLVA_BACKEND = 'opencode'
    env.YYLVA_OPENCODE_READ_ONLY = '0'
  }

  async function start() {
    daemon = spawn(join(bin, 'yylva-d'), [], { cwd: root, env, stdio: ['ignore', 'pipe', 'pipe'] })
    daemon.once('error', () => fixtureErrors.push('could not start the private daemon'))
    for (const stream of [daemon.stdout, daemon.stderr]) stream.on('data', data => { daemonLog += data })
    await until(() => existsSync(runtime), 'private daemon startup')
    assert.equal(lstatSync(runtime).mode & 0o777, 0o600)
    info = JSON.parse(readFileSync(runtime))
    assert.equal(info.protocol, 10)
    assert.equal(info.pid, daemon.pid)
    await request('/health', null, 401)
    const health = await request('/health')
    assert.equal(health.protocol, 10)
    assert.equal(health.backend, env.YYLVA_BACKEND)
    assert.equal(health.pid, daemon.pid)
  }

  async function stop() {
    if (!daemon?.pid || daemon.exitCode !== null || daemon.signalCode !== null) return
    const exit = once(daemon, 'exit', { signal: AbortSignal.timeout(6000) })
    daemon.kill('SIGTERM')
    try {
      assert.equal((await exit)[0], 0)
    } finally {
      if (daemon.exitCode === null && daemon.signalCode === null) daemon.kill('SIGKILL')
    }
  }

  async function until(check, label) {
    const end = Date.now() + 8000
    do {
      assert.deepEqual(fixtureErrors, [])
      assert.equal(daemon.exitCode, null, 'daemon exited before ' + label)
      const result = await check()
      if (result) return result
      await delay(30)
    } while (Date.now() < end)
    assert.fail('timeout waiting for ' + label)
  }

  async function request(path, payload, expected = 200, method = payload ? 'POST' : 'GET') {
    const result = await fetch('http://127.0.0.1:' + info.port + '/v1' + path, {
      method, redirect: 'error', signal: AbortSignal.timeout(5000),
      headers: expected === 401 ? {} : { authorization: 'Bearer ' + info.token, 'content-type': 'application/json' },
      body: payload ? JSON.stringify(payload) : undefined,
    })
    const raw = await result.text()
    checkPrivate(raw)
    assert.deepEqual(fixtureErrors, [])
    assert.equal(result.status, expected, path)
    return JSON.parse(raw)
  }

  function checkState() {
    assert.deepEqual(fixtureErrors, [])
    for (const dir of [env.XDG_STATE_HOME, env.XDG_CONFIG_HOME, env.XDG_DATA_HOME, env.XDG_CACHE_HOME]) {
      for (const file of readdirSync(dir, { recursive: true })) {
        const location = join(dir, file)
        if (lstatSync(location).isFile()) checkPrivate(readFileSync(location))
      }
    }
    checkPrivate(daemonLog)
  }

  async function close() {
    try {
      await stop()
    } finally {
      for (const url of servers.keys()) disconnect(url)
      rmSync(root, { recursive: true, force: true })
    }
  }

  return { root, project, other, env, store, fixtureErrors, cli, profile, profileLine, listen, disconnect,
    openCode, start, stop, until, request, checkPrivate, checkState, close, get token() { return info.token } }
}
