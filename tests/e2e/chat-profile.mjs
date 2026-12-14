// Run after a locked debug build of yylva and yylva-d. All participants are local.
import assert from 'node:assert/strict'
import { randomUUID } from 'node:crypto'
import { existsSync, lstatSync, readFileSync, readdirSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { chatHarness } from './chat-harness.mjs'

const keys = Array.from({ length: 4 }, () => 'fixture-' + randomUUID())
const advice = 'Reviewed project instruction ' + randomUUID()
const unreviewed = 'Unreviewed instruction ' + randomUUID()
const upstreamError = 'Private upstream response ' + randomUUID()
const image = 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jRfoAAAAASUVORK5CYII='
const attachment = { name: 'chat.png', source: { type: 'inline' }, uri: 'data:image/png;base64,' + image }
const harness = chatHarness(keys, [advice, unreviewed, upstreamError])
const { root, project, other, env, store, fixtureErrors, cli, profile, listen,
  start, stop, until, request, checkPrivate, checkState, close } = harness
const calls = []
const gateways = []
let response = 'answer'

async function gateway() {
  const fixture = {}
  const url = await listen(async (req, res) => {
    const anthropic = fixture.kind === 'anthropic'
    assert.equal(req.method, 'POST')
    assert.equal(req.url, anthropic ? '/v1/messages' : '/v1/chat/completions')
    if (anthropic) {
      assert(req.headers['x-api-key'] === fixture.key && !req.headers.authorization, 'unexpected Anthropic credential')
      assert.equal(req.headers['anthropic-version'], '2023-06-01')
    } else {
      assert(req.headers.authorization === 'Bearer ' + fixture.key && !req.headers['x-api-key'], 'unexpected bearer credential')
    }
    let raw = ''
    for await (const part of req) raw += part
    checkPrivate(raw, [...keys, root, unreviewed, harness.token])
    const body = JSON.parse(raw)
    assert.equal(body.model, fixture.model)
    assert(!('tools' in body) && !('tool_choice' in body))
    if (!anthropic) assert.equal(body.messages[0].role, 'system')
    const system = anthropic ? body.system : body.messages.shift().content
    assert.match(system, /What repo are we working in today/)
    assert(body.messages.every(m => ['user', 'assistant'].includes(m.role)))
    checkPrivate(JSON.stringify(body.messages), [advice])
    calls.push({ endpoint: fixture.url, system, messages: body.messages })
    const reply = (status, data) => res.writeHead(status, { 'content-type': 'application/json' }).end(JSON.stringify(data))
    if (response === 'rate') return reply(429, { error: upstreamError })
    if (response === 'redirect') {
      return res.writeHead(307, { location: gateways[1].url + '/unexpected-redirect' }).end()
    }
    if (response === 'tool') {
      return reply(200, { choices: [{ message: { role: 'assistant', tool_calls: [{
        id: 'tool', type: 'function', function: { name: 'write_file', arguments: JSON.stringify({ path: 'marker', content: 'changed' }) },
      }] } }] })
    }
    return reply(200, anthropic ? { content: [{ type: 'text', text: 'Anthropic reply' }] }
      : { choices: [{ message: { role: 'assistant', content: 'Gateway reply' } }] })
  })
  fixture.url = url + '/v1'
  gateways.push(fixture)
  return fixture
}

function save(fixture, key, approval = {}) {
  const selected = profile('save', { kind: fixture.kind, base_url: fixture.url, model: fixture.model, api_key: key, ...approval })
  assert.match(selected.provider_id, /^yylva-chat-[a-zA-Z0-9]+$/)
  assert.equal(selected.has_key, true)
  assert.equal(lstatSync(store).mode & 0o777, 0o600)
  assert.deepEqual(profile('show'), selected)
  if (key) fixture.key = key
  return { providerID: selected.provider_id, id: selected.model }
}

async function catalog(model) {
  const models = (await request('/catalog/models')).data
  const providers = (await request('/catalog/providers')).data
  assert(models.some(row => row.providerID === model.providerID && row.id === model.id && row.enabled))
  assert(providers.some(row => row.id === model.providerID && row.name.includes('127.0.0.1:')))
  assert.equal(providers.filter(row => row.id.startsWith('yylva-chat-')).length, 1)
}

async function create(workspace, model) {
  const body = { workspace, model, request_id: randomUUID() }
  const created = await request('/sessions', body)
  assert.match(created.session_id, /^ses-ychat-/)
  assert.deepEqual(await request('/sessions', body), created)
  await request('/sessions', { ...body, title: 'different intent' }, 409)
  return created.session_id
}

const route = id => '/sessions/' + id
const prompt = (id, text) => ({ session_id: id, text, request_id: randomUUID() })
async function turn(id, body, mode = 'answer') {
  response = mode
  const count = calls.length
  const path = route(id)
  // Repeat CLI text turns over HTTP with the same ID. Both clients must see
  // the same receipt and the gateway must receive just one request.
  const queued = body.files || mode !== 'answer'
    ? await request(path + '/continue', body)
    : cli(['continue', id, body.text, '--request-id', body.request_id, '--json'])
  assert.equal(queued.status, 'queued')
  assert.deepEqual(await request(path + '/continue', body), queued)
  const detail = await until(async () => {
    const { data } = await request(path)
    return ['done', 'failed'].includes(data.status) && data
  }, 'chat outcome')
  assert.equal(detail.status, mode === 'answer' ? 'done' : 'failed', mode)
  if (mode === 'rate') assert.match(detail.error, /429/)
  if (mode === 'redirect') assert.match(detail.error, /307/)
  if (mode === 'tool') assert.match(detail.error, /tools/i)
  assert.deepEqual(fixtureErrors, [])
  assert.equal(calls.length, count + 1, 'one provider call per prompt including retry')
  return calls.at(-1)
}

try {
  const agents = join(project, 'AGENTS.md')
  writeFileSync(agents, advice)
  writeFileSync(join(other, 'AGENTS.md'), unreviewed)
  writeFileSync(join(env.HOME, 'AGENTS.md'), unreviewed)
  writeFileSync(join(project, 'marker'), 'original')
  const first = Object.assign(await gateway(), { kind: 'hermes', model: 'fixture/model' })
  const next = Object.assign(await gateway(), { kind: first.kind, model: first.model })
  await start()
  assert.equal(profile('show'), null)
  const review = profile('preview', { kind: first.kind, base_url: first.url, model: first.model, project })
  assert.equal(review.text, advice)
  const approval = { project, digest: review.digest }
  const model = save(first, keys[0], approval)
  await catalog(model)
  await request('/sessions', { workspace: project, model }, 400)
  await request('/sessions', { workspace: project, request_id: randomUUID(), model: { ...model, id: 'different' } }, 502)
  const id = await create(project, model)
  const path = route(id)
  await request(path + '/continue', { session_id: id, text: 'Missing request identity' }, 400)
  const initial = { ...prompt(id, 'First private turn'), files: [attachment] }
  const call = await turn(id, initial)
  assert.equal(call.system.split(advice).length, 2)
  assert.deepEqual(call.messages, [{ role: 'user', content: [
    { type: 'text', text: initial.text }, { type: 'image_url', image_url: { url: attachment.uri } },
  ] }])
  await request(path + '/continue', { ...initial, text: 'conflicting intent' }, 409)
  await request(path + '/continue', { ...prompt(id, 'Change model'), model: { ...model, id: 'different' } }, 403)
  assert.deepEqual((await request(path)).data.model, model)
  const list = (await request('/sessions')).sessions
  assert(list.some(row => row.id === id && row.agent === 'plan' && row.workspace === project))
  assert.deepEqual(cli(['sessions', '--json']).sessions, list)
  const messages = (await request(path + '/messages?order=asc')).messages
  assert.deepEqual(messages.map(m => [m.role, m.text]), [['user', initial.text], ['assistant', 'Gateway reply']])
  assert.deepEqual(cli(['messages', id, '--json']).messages, [...messages].reverse())

  assert.deepEqual(save(first, keys[1], approval), model)
  const second = await turn(id, prompt(id, 'Second private turn'))
  assert(second.system.includes(advice))
  assert.deepEqual(second.messages.map(m => m.role), ['user', 'assistant', 'user'])
  for (const workspace of [other, env.HOME]) {
    const different = await create(workspace, model)
    const isolated = await turn(different, prompt(different, 'Independent chat'))
    assert(!isolated.system.includes(advice))
    assert.equal(isolated.messages.length, 1)
  }

  writeFileSync(agents, unreviewed)
  const before = calls.length
  const stale = await request(path + '/continue', prompt(id, 'Stale review'), 502)
  assert.match(stale.error, /AGENTS\.md/)
  await request('/sessions', { workspace: project, request_id: randomUUID(), model }, 502)
  assert.equal(calls.length, before)
  assert.deepEqual(save(first, ''), model)
  const revoked = await turn(id, prompt(id, 'No more instructions'))
  assert(!revoked.system.includes(advice))
  assert.deepEqual(revoked.messages, [
    ...second.messages, { role: 'assistant', content: 'Gateway reply' }, { role: 'user', content: 'No more instructions' },
  ])
  // Failed turns may be displayed locally. They must never become part of a
  // later request, even after the daemon reopens the conversation from disk.
  const history = [...revoked.messages, { role: 'assistant', content: 'Gateway reply' }]
  await request(path + '/continue', { ...prompt(id, 'Invalid image'), files: [{ ...attachment, uri: next.url + '/file' }] }, 502)
  for (const mode of ['rate', 'redirect', 'tool']) {
    const failed = await turn(id, prompt(id, mode), mode)
    assert.deepEqual(failed.messages, [...history, { role: 'user', content: mode }])
    assert(!failed.system.includes(advice))
  }
  assert.equal(readFileSync(join(project, 'marker'), 'utf8'), 'original')
  assert.deepEqual(readdirSync(project).sort(), ['AGENTS.md', 'marker'])

  await stop()
  await start()
  await catalog(model)
  const prior = calls.length
  await request(path + '/continue', initial)
  const resumed = await turn(id, prompt(id, 'Resume after restart'))
  assert.equal(calls.length, prior + 1)
  assert.deepEqual(resumed.messages, [...history, { role: 'user', content: 'Resume after restart' }])
  assert(!resumed.system.includes(advice))

  const replacement = save(next, keys[2])
  assert.notEqual(replacement.providerID, model.providerID)
  await catalog(replacement)
  await request(path + '/continue', prompt(id, 'No cross-route history'), 502)
  await request('/sessions', { workspace: project, model, request_id: randomUUID() }, 502)
  const fresh = await create(project, replacement)
  const clean = await turn(fresh, prompt(fresh, 'Fresh start'))
  assert.equal(clean.endpoint, next.url)
  assert.deepEqual(clean.messages, [{ role: 'user', content: 'Fresh start' }])
  assert(!clean.system.includes(advice))

  next.kind = 'anthropic'
  const anthropic = save(next, keys[3])
  assert.notEqual(anthropic.providerID, replacement.providerID)
  await catalog(anthropic)
  const last = await create(project, anthropic)
  const final = await turn(last, { ...prompt(last, 'Second protocol'), files: [attachment] })
  assert.deepEqual(final.messages, [{ role: 'user', content: [
    { type: 'text', text: 'Second protocol' },
    { type: 'image', source: { type: 'base64', media_type: 'image/png', data: image } },
  ] }])
  assert.equal((await request(route(last) + '/messages')).messages[0].text, 'Anthropic reply')
  assert.equal(profile('clear'), null)
  assert(!existsSync(store))
  const end = calls.length
  await request(route(last) + '/continue', prompt(last, 'Cleared'), 502)
  await stop()
  assert.equal(calls.length, end)
  assert.equal(calls.length, 11, 'only expected gateway requests were sent')
  assert.deepEqual(fixtureErrors, [])
  checkState()
  console.log('Private chat passed on two loopback gateways with exact retries, scoped guidance, key rotation and inline images.')
} finally {
  await close()
}
