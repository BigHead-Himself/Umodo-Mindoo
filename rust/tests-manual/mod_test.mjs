// The mod of the hidden chats (mod/hooks/register.tsx) in a make-believe Claude Code: a recodoo chat hears a sentence grow
// and hands in the voice track that the processing reads, and a tidydoo chat writes its text.
//
//   npm i esbuild@0.25.0   (in any folder)
//   node mod_test.mjs <that folder>\node_modules\esbuild\lib\main.js
import { mkdtempSync, mkdirSync, readFileSync, writeFileSync, existsSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'
import { fileURLToPath, pathToFileURL } from 'node:url'
import assert from 'node:assert/strict'

const esbuild = await import(pathToFileURL(process.argv[2]))
const source = join(dirname(fileURLToPath(import.meta.url)), '../../mod/hooks/register.tsx')
const dir = mkdtempSync(join(tmpdir(), 'mindoo-mod-')).replace(/\\/g, '/')
const { code } = await esbuild.transform(readFileSync(source, 'utf8'), { loader: 'tsx', format: 'esm' })

/** One chat: the module on its own, with what Claude Code would give it. */
async function chat(id, role) {
  const root = `${dir}/${id}`
  for (const d of ['state', 'out', 'prompts', 'ses/voice']) mkdirSync(`${root}/${d}`, { recursive: true })
  writeFileSync(`${root}/state/${id}.role`, Object.entries({ session: `${root}/ses`, ...role }).map(([k, v]) => `${k}=${v}`).join('\n'))
  writeFileSync(`${root}/prompts/tidydoo.md`, 'Tidy it. {{MISSPELLINGS}}')
  const file = `${root}/register.mjs`
  writeFileSync(file, code)
  const hooks = {}
  let box = { text: '' }
  let tick = () => {}
  const said = { commands: [], models: [] }
  const env = { S2T_ID: id, MINDOO_ROOT: root, S2T_ACCOUNT: 'b' }
  const $ = {
    env: { get: async (k) => env[k] },
    fs: {
      read: async (p) => readFileSync(p, 'utf8'),
      write: async (p, t) => writeFileSync(p, t),
      exists: async (p) => existsSync(p),
    },
    process: { hookEnv: async () => ({ CLAUDE_PID: '1' }) },
    command: { list: async () => [], run: async (c) => void said.commands.push(c.command) },
    clock: { every: (_ms, f) => void (tick = f) },
    session: { model: async () => 'haiku', id: async () => 'x' },
    prompt: { read: async () => box, fill: async (b) => void (box = b) },
    model: { complete: async (q) => (said.models.push(q), { isAnswered: true, text: 'Tidy.' }) },
  }
  const on = (name, a, b) => {
    hooks[name] = b ?? a
    return { catch: () => {} }
  }
  ;(await import(pathToFileURL(file))).register(on)
  const pass = async () => ({})
  await hooks['session.start']($, { isInteractive: true }, pass)
  const wait = (ms) => new Promise((r) => setTimeout(r, ms))
  return {
    root,
    said,
    hear: (text) => ((box = { text }), hooks['prompt.change']($, { text }, pass)),
    release: () => writeFileSync(`${root}/state/${id}.release`, 'why=test\n'),
    submit: (text) => ((box = { text: '' }), hooks['prompt.submit']($, { text, origin: { kind: 'voice' } }, pass)),
    ticks: async (n) => {
      for (let i = 0; i < n; i++) {
        tick()
        await wait(20)
      }
    },
  }
}

const before = Date.now() * 1000
const r = await chat('c1', { role: 'recodoo', chunk: 2 })
for (const t of ['Open', 'Open the men', 'Open the menu', 'Open the menu then']) await r.hear(t)
r.release()
await r.submit('Open the menu, then close it.')
await r.ticks(10)
const lines = readFileSync(`${r.root}/ses/voice/c1.tcore`, 'utf8').trim().split('\n').map((l) => JSON.parse(l))
assert.deepEqual(lines[0], {
  umodo: 'track/1',
  kind: 'mindoo.heard/1',
  shape: 'event',
  source: { program: 'mindoo', chat: 'c1', account: 'b', chunk: 2 },
})
let text = ''
for (const l of lines.slice(1, -1)) text = text.slice(0, l.v.keep) + l.v.add
assert.equal(text, 'Open the menu, then close it.')
assert.deepEqual(lines.at(-1).v, { final: 'Open the menu, then close it.' })
assert.ok(lines.slice(1).every((l, i, a) => Number.isInteger(l.t) && l.t >= before && (i === 0 || l.t >= a[i - 1].t)))
assert.deepEqual(r.said.commands, ['exit'])

const t = await chat('c2', { role: 'tidydoo', engine: 'complete', model: 'sonnet', effort: 'high' })
await t.hear('uh tidy this please')
t.release()
await t.submit('uh tidy this please')
await t.ticks(10)
assert.equal(readFileSync(`${t.root}/out/clip-c2.txt`, 'utf8'), 'Tidy.\n')
assert.deepEqual([t.said.models[0].model, t.said.models[0].effort], ['sonnet', 'high'])

if (process.argv[3]) writeFileSync(process.argv[3], readFileSync(`${r.root}/ses/voice/c1.tcore`))
rmSync(dir, { recursive: true })
console.log('ok')
