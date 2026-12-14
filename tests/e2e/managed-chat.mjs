// Offline proof of the local managed OpenCode path. Both listeners and all
// client state are disposable. No installed service or credentials are used.
import assert from 'node:assert/strict'
import { randomUUID } from 'node:crypto'
import { writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { chatHarness } from './chat-harness.mjs'

const keys = [randomUUID(), randomUUID()]
const authorization = secret => 'Basic ' + Buffer.from('opencode:' + secret).toString('base64')
const advice = 'Reviewed project guidance ' + randomUUID()
const unreviewed = 'Unreviewed text ' + randomUUID()
const guidance = 'What repo are we working in today'
const harness = chatHarness([...keys, ...keys.map(authorization)], [advice, unreviewed, guidance])
const { project, other, listen, disconnect, openCode, start, stop, request, profile, cli,
  checkPrivate, checkState, close } = harness
const agents = join(project, 'AGENTS.md')
const model = { providerID: 'fixture-provider', id: 'fixture/model' }
const elsewhere = { providerID: 'another-provider', id: model.id }
const selection = { kind: 'managed', service_id: 'opencode', provider_id: model.providerID, model: model.id }

function approve(service_id = 'opencode') {
  const input = { ...selection, service_id, project }
  const preview = profile('preview', input)
  assert.equal(preview.text, advice)
  const saved = profile('save', { ...input, digest: preview.digest })
  assert.equal(saved.has_key, false)
  assert.equal(saved.service_id, service_id)
}

async function fakeService(label, password) {
  const sessions = new Map()
  const prompts = []
  const url = await listen(async (req, res) => {
    assert(req.headers.authorization === authorization(password), 'unexpected OpenCode credential')
    const route = new URL(req.url, 'http://127.0.0.1')
    const reply = data => res.writeHead(200, { 'content-type': 'application/json' }).end(JSON.stringify({ data }))
    let raw = ''
    for await (const chunk of req) raw += chunk
    const input = raw && JSON.parse(raw)
    if (route.pathname === '/api/session' && req.method === 'POST') {
      checkPrivate(raw)
      const id = 'ses-' + label + '-' + randomUUID()
      const { location, title, model } = input
      sessions.set(id, { detail: { id, title, location, model }, checks: 0, messages: [] })
      return reply({ id })
    }

    const match = /^\/api\/session\/([^/]+)(\/(?:prompt|message))?$/.exec(route.pathname)
    assert(match, 'unexpected upstream operation')
    const [, id, suffix] = match
    const session = sessions.get(id)
    assert(session, 'request reached a service that does not own this conversation')
    if (!suffix && req.method === 'GET') {
      session.checks++
      // Rotate the service file before the daemon can consume the reply.
      if (session.swap) openCode(session.swap)
      return reply(session.detail)
    }
    if (suffix === '/prompt' && req.method === 'POST') {
      checkPrivate(raw, [...keys, unreviewed, harness.token])
      const { text } = input
      prompts.push({ id, text })
      const message = {
        id: 'msg-' + randomUUID(), sessionID: id, type: 'user', text,
        content: [{ type: 'text', text }], parts: [{ type: 'text', text }],
        createdAt: session.messages.length + 1,
      }
      session.messages.push(message)
      return reply({ id: message.id })
    }
    assert.equal(suffix, '/message')
    assert.equal(req.method, 'GET')
    const page = [...session.messages]
    if (route.searchParams.get('order') !== 'asc') page.reverse()
    return reply(page)
  })
  return { url, password, sessions, prompts }
}

async function create(service, workspace = project, selected = model, device_id = 'local') {
  const spec = { workspace, model: selected, device_id, request_id: randomUUID() }
  const result = await request('/sessions', spec)
  assert.deepEqual(await request('/sessions', spec), result)
  const session = service.sessions.get(result.session_id)
  assert(session)
  assert.equal(session.detail.location.directory, workspace)
  assert.deepEqual(session.detail.model, selected)
  return { id: result.session_id, session }
}

const path = id => '/sessions/' + id
const prompt = (id, text) => ({ session_id: id, text, request_id: randomUUID() })

async function send(service, id, text, device_id = 'local') {
  const before = service.prompts.length
  const body = { ...prompt(id, text), device_id }
  const turn = path(id) + '/continue'
  const result = await request(turn, body)
  assert.equal(result.status, 'queued')
  assert.deepEqual(await request(turn, body), result)
  assert.equal(service.prompts.length, before + 1)
  assert.equal(service.prompts.at(-1).id, id)
  return service.prompts.at(-1).text
}

function assertOriginal(messages, originals) {
  assert.equal(messages.length, originals.length)
  for (const [i, message] of messages.entries()) {
    assert.equal(message.role, 'user')
    assert.equal(message.text, originals[i])
    assert.equal(message.parts.text, originals[i])
    assert.equal(message.parts.content[0].text, originals[i])
    assert.equal(message.parts.parts[0].text, originals[i])
  }
}

async function checkHistory(id, first, second) {
  const messages = path(id) + '/messages?order='
  assertOriginal((await request(messages + 'asc')).messages, [first, second])
  assertOriginal((await request(messages + 'desc')).messages, [second, first])
}

async function denyModelChange(id) {
  await request(path(id) + '/action/model', { requestId: randomUUID(), model: elsewhere }, 409)
  await request(path(id) + '/continue', { ...prompt(id, 'Change provider'), model: elsewhere }, 409)
}

try {
  const local = await fakeService('local', keys[0])
  const peer = await fakeService('peer', keys[1])
  openCode(local)
  await start()
  writeFileSync(agents, advice)
  writeFileSync(join(other, 'AGENTS.md'), unreviewed)
  // The interview should work without opting in to a profile, project
  // sharing or a paid key. Follow-ups still carry exactly the user's text.
  const first = await create(local)
  const outline = 'Help me plan a migration'
  const answer = 'Keep the old API'
  const firstTurn = await send(local, first.id, outline)
  assert(firstTurn.includes(guidance) && firstTurn.endsWith(outline))
  assert(firstTurn.includes('ownership') && !firstTurn.includes(advice))
  assert.equal(await send(local, first.id, answer), answer)
  await checkHistory(first.id, outline, answer)
  const home = await request('/sessions', { workspace: harness.env.HOME, request_id: randomUUID() })
  const homeTurn = await send(local, home.session_id, 'Plan a change')
  assert(homeTurn.includes(guidance) && !homeTurn.includes(advice))
  const custom = await request('/sessions', { workspace: project, agent: 'custom', request_id: randomUUID() })
  assert.equal(await send(local, custom.session_id, outline), outline)
  approve()

  const { id, session } = await create(local)
  const text = 'Plan a change.\n\nUser message:\nPreserve this line too.'
  const followup = 'Continue with the existing plan.'
  const guided = await send(local, id, text)
  assert(session.checks >= 1)
  assert(guided.includes(guidance) && guided.includes(text))
  assert.equal(guided.split(advice).length, 2)
  assert.equal(await send(local, id, followup), followup)
  await checkHistory(id, text, followup)
  await denyModelChange(id)
  checkState()

  const outside = await create(local, other)
  const planned = await send(local, outside.id, 'Another project')
  assert(planned.includes(guidance) && !planned.includes(advice))
  const different = await create(local, project, elsewhere)
  assert.equal(await send(local, different.id, 'Another provider'), 'Another provider')

  // Reject a service whose actual selection disagrees with the request.
  for (const mismatch of [
    { model: elsewhere }, { model: { ...model, id: 'other' } },
    { location: { directory: other } }, { location: {} }, { id: 'ses-not-requested' },
  ]) {
    const target = await create(local)
    Object.assign(target.session.detail, mismatch)
    const before = local.prompts.length
    await request(path(target.id) + '/continue', prompt(target.id, 'Check before sharing'), 502)
    assert(target.session.checks >= 1)
    assert.equal(local.prompts.length, before)
  }

  const race = await create(local)
  race.session.swap = peer
  try {
    assert((await send(local, race.id, 'Pin this turn')).includes(advice))
    assert(race.session.checks >= 1)
    assert.equal(peer.prompts.length, 0)
  } finally {
    openCode(local)
  }

  const stale = await create(local)
  const before = local.prompts.length
  writeFileSync(agents, unreviewed)
  await request(path(stale.id) + '/continue', prompt(stale.id, 'Stale review'), 502)
  await request('/sessions', { workspace: project, model, request_id: randomUUID() }, 502)
  assert.equal(local.prompts.length, before)
  writeFileSync(agents, advice)

  const revoked = await create(local)
  profile('save', selection)
  await request(path(revoked.id) + '/continue', prompt(revoked.id, 'Approval revoked'), 502)
  assert.equal(local.prompts.length, before)
  const unshared = await create(local)
  const raw = await send(local, unshared.id, 'No project sharing')
  assert(raw.includes(guidance) && !raw.includes(advice))
  approve()

  // A local service selection never authorizes forwarding to a paired device.
  await request('/devices', { id: 'peer', kind: 'opencode', url: peer.url, password: peer.password })
  await request(path(id) + '/continue', { ...prompt(id, 'Change owner'), device_id: 'peer' }, 409)
  const remote = await create(peer, project, model, 'peer')
  assert.equal(await send(peer, remote.id, 'Remote only', 'peer'), 'Remote only')
  assert.equal(peer.prompts.length, 1)
  await request('/devices/peer', null, 200, 'DELETE')

  approve('native')
  const mismatch = await create(local)
  assert.equal(await send(local, mismatch.id, 'Backend mismatch'), 'Backend mismatch')
  await stop()
  await start()
  await denyModelChange(id)
  await checkHistory(id, text, followup)
  // Disconnect the only configured listener. The fallback must read the
  // sanitized cache, including every provider rendering of the user text.
  disconnect(local.url)
  await checkHistory(id, text, followup)
  assertOriginal(cli(['messages', id, '--json']).messages, [followup, text])
  await stop()
  checkState()
  console.log('Managed chat passed with service pinning, first-turn guidance, private cache and remote isolation.')
} finally {
  await close()
}
