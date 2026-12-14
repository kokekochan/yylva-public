// Test the installed Qt desktop against the debug CLI and daemon. Only the
// host process adapter and the upstream model use synthetic loopback servers.
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { randomUUID } from 'node:crypto'
import { once } from 'node:events'
import { readFileSync, writeFileSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import { chatHarness } from './chat-harness.mjs'

const key = 'fixture-' + randomUUID()
const bridgeToken = randomUUID()
const advice = 'Reviewed desktop instruction ' + randomUUID()
const rejected = 'Private rate limit detail ' + randomUUID()
const model = 'fixture/model:latest'
const prompt = 'Plan a desktop change'
const answer = 'First inspect the project'
const followUp = 'How do I test it?'
const retryAnswer = 'Run the desktop checks'
const imagePrompt = 'Inspect this image'
const imageAnswer = 'One small pixel'
const image = 'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII='
const harness = chatHarness([key, bridgeToken], [advice, rejected])
const { root, project, env, fixtureErrors, listen, profileLine, profile, request, checkPrivate } = harness
const calls = []
const jobs = []

async function gateway(req, res) {
  assert.equal(req.method, 'POST')
  assert.equal(req.url, '/v1/chat/completions')
  assert(req.headers.authorization === 'Bearer ' + key, 'incorrect gateway authorization')
  let raw = ''
  for await (const part of req) raw += part
  checkPrivate(raw, [root, key, bridgeToken, harness.token])
  const body = JSON.parse(raw)
  assert.equal(body.model, model)
  assert(!body.tools)
  const [system, ...messages] = body.messages
  assert.equal(system.role, 'system')
  assert.equal(system.content.split(advice).length, 2)
  checkPrivate(JSON.stringify(messages))
  calls.push(messages)
  const reply = (status, data) => res.writeHead(status, { 'content-type': 'application/json' }).end(JSON.stringify(data))
  if (calls.length === 2) return reply(429, { error: rejected })
  const content = [answer, null, retryAnswer, imageAnswer][calls.length - 1]
  assert(content, 'unexpected extra desktop request')
  reply(200, { choices: [{ message: { role: 'assistant', content } }] })
}

// Allow only this fixture's profile and approved project. Qt supplies the
// unmodified stdin line, never an executable, pathname to read or argv.
async function processBridge(base) {
  let digest
  return listen(async (req, res) => {
    assert.equal(req.method, 'POST')
    assert(req.headers.authorization === 'Bearer ' + bridgeToken, 'incorrect process bridge authorization')
    const action = req.url.slice(1)
    assert(['show', 'preview', 'save'].includes(action))
    let line = ''
    for await (const part of req) {
      line += part
      assert(line.length < 16384)
    }
    if (action === 'show') {
      assert(!line)
    } else {
      assert(/^[^\n]+\n$/.test(line), 'the helper needs a single stdin line')
      const expected = { kind: 'hermes', base_url: base, model, project }
      if (action === 'save') {
        assert(digest)
        Object.assign(expected, { digest, api_key: key })
      }
      const payload = JSON.parse(line)
      assert(Object.keys(payload).length === Object.keys(expected).length &&
        Object.keys(expected).every(field => payload[field] === expected[field]), 'unexpected profile input')
    }
    const output = profileLine(action, line)
    if (action === 'preview') digest = JSON.parse(output).preview.digest
    jobs.push(action)
    res.writeHead(200, { 'content-type': 'application/json' }).end(output)
  })
}

async function desktop(runtime) {
  const template = readFileSync(new URL('../qt-daemon/Chat.qml', import.meta.url), 'utf8')
  const fixture = join(root, 'Chat.qml')
  // Only the private fixture file receives runtime details. No argv, captured
  // screenshots or persistent QML cache contains the temporary credentials.
  const source = template.replace('readonly property var fixtureRuntime: null',
    () => 'readonly property var fixtureRuntime: (' + JSON.stringify(runtime) + ')')
  writeFileSync(fixture, source, { mode: 0o600 })
  // The CI container and the checkout can have different owners. Trust
  // only this repository while staging tracked QML in the private HOME.
  const qtEnv = {
    ...env, PATH: process.env.PATH, GIT_CONFIG_COUNT: '1',
    GIT_CONFIG_KEY_0: 'safe.directory',
    GIT_CONFIG_VALUE_0: resolve(fileURLToPath(new URL('../..', import.meta.url))),
  }
  if (process.env.QMLTESTRUNNER) qtEnv.QMLTESTRUNNER = process.env.QMLTESTRUNNER
  const stage = fileURLToPath(new URL('./qt-desktop.sh', import.meta.url))
  const runner = spawn('bash', [stage, '--fixture', fixture], {
    env: qtEnv, stdio: ['ignore', 'pipe', 'pipe'], detached: true,
  })
  let output = ''
  for (const stream of [runner.stdout, runner.stderr]) stream.on('data', data => { output += data })
  // Kill the entire scratch stage, including qmltestrunner, if Qt hangs.
  const timeout = setTimeout(() => {
    if (runner.exitCode === null && runner.signalCode === null) process.kill(-runner.pid, 'SIGKILL')
  }, 75000)
  try {
    const [status] = await once(runner, 'close')
    checkPrivate(output, [key, bridgeToken, advice, rejected, harness.token])
    process.stdout.write(output)
    assert.deepEqual(fixtureErrors, [])
    assert.equal(status, 0)
    assert.match(output, /PASS .*DesktopChat::test_firstRunThroughRetry/)
  } finally {
    clearTimeout(timeout)
  }
}

try {
  writeFileSync(join(project, 'AGENTS.md'), advice)
  await harness.start()
  assert.equal(profile('show'), null)
  const base = (await listen(gateway)) + '/v1'
  const bridge = await processBridge(base)
  const { port, token, protocol } = JSON.parse(readFileSync(join(env.XDG_RUNTIME_DIR, 'yylva/daemon.json')))
  await desktop({ port, token, protocol, project, base, bridge, bridgeToken, model, key, advice,
    prompt, answer, followUp, retryAnswer, image, imagePrompt, imageAnswer })
  assert.deepEqual(jobs, ['show', 'show', 'preview', 'save'])
  const saved = profile('show')
  assert(saved.has_key && saved.project === project && saved.model === model)
  const sessions = (await request('/sessions')).sessions
  assert.equal(sessions.length, 1)
  const [{ id, workspace }] = sessions
  assert.match(id, /^ses-ychat-/)
  assert.equal(workspace, project)
  const path = '/sessions/' + id
  assert.deepEqual((await request(path)).data.model, { providerID: saved.provider_id, id: model })
  const transcript = (await request(path + '/messages?order=asc')).messages
  const first = [{ role: 'user', content: prompt }]
  const next = [...first, { role: 'assistant', content: answer }, { role: 'user', content: followUp }]
  // The repeated turn must not replay a failed request in model history.
  const last = [...next, { role: 'assistant', content: retryAnswer }, { role: 'user', content: [
    { type: 'text', text: imagePrompt }, { type: 'image_url', image_url: { url: image } },
  ] }]
  assert.deepEqual(calls, [first, next, next, last])
  assert.deepEqual(transcript.filter(m => m.role === 'assistant').map(m => m.text), [answer, retryAnswer, imageAnswer])
  await harness.stop()
  profile('clear')
  harness.checkState()
  console.log('Qt chat passed with first-run setup, private CLI, default gateway, retry and inline image.')
} finally {
  await harness.close()
}
