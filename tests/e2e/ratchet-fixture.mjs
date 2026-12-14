// Use Rozenregen's real command bus, SQLite and scoped remote listener. Only
// the provider is fake, keeping the run active until the test shuts it down.
import assert from 'node:assert/strict'
import { mkdirSync, renameSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { pathToFileURL } from 'node:url'

const [repo, root] = process.argv.slice(2)
const { createHarnessServer } = await import(pathToFileURL(join(repo, 'server.mjs')))
const workspace = join(root, 'workspace')
mkdirSync(workspace)
const server = createHarnessServer({
  host: '127.0.0.1', port: 0, remotePort: 0,
  dataDir: join(root, 'ratchet'), researchDir: join(root, 'research'),
  discoveryFn: async () => ({ available: false }),
  providerStatusesFn: () => ({}),
  routeTaskFn: (_, { signal }) => new Promise((_, reject) => {
    signal.addEventListener('abort', () => reject(signal.reason), { once: true })
  })
})
const { remoteUrl } = await server.start()
const { id } = await server.dispatch({ action: 'new', title: 'Bridge fixture', cwd: workspace })
const { run_id } = await server.dispatch({
  action: 'run_direct', id, executor: 'codex', task: 'Offline bridge check'
})
assert.equal(server.getRun(run_id).status, 'running')
for (const [name, scopes] of [
  ['reader', ['status_summary', 'list_runs', 'get_run', 'events', 'pending_decisions']],
  ['limited', ['status_summary']]
]) {
  const { token } = await server.dispatch({ action: 'issue_remote_token', name, scopes })
  writeFileSync(join(root, name), token, { mode: 0o600 })
}
// A separate synthetic requester queues a decision. The bridge never gets this scope.
const { token: requester } = await server.dispatch({
  action: 'issue_remote_token', name: 'requester', scopes: ['stop']
})
const pending = await fetch(remoteUrl + '/remote/v1/stop', {
  method: 'POST',
  headers: { authorization: 'Bearer ' + requester, 'content-type': 'application/json' },
  body: JSON.stringify({ id, runId: run_id })
})
assert.equal((await pending.json()).status, 'approval_required')
process.once('SIGUSR2', async () => {
  await server.dispatch({ action: 'stop', id, runId: run_id, wait: true })
})
process.once('SIGTERM', () => server.close())
writeFileSync(join(root, 'starting'), JSON.stringify({ remoteUrl, run_id }))
renameSync(join(root, 'starting'), join(root, 'ready'))
