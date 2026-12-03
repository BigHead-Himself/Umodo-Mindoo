import type { Register } from 'claude-code'

// speech2text-claude: the mod of the hidden dictation chats of Mindoo (installed in %LOCALAPPDATA%\Umodo\Mindoo, code
// in the Umodo repository, apps/mindoo; README.md there).
// Loaded only in those chats: their session settings (settings.json there) set CLAUDE_CODE_PLUGIN_DIRS to
// this folder, and the daemon (rust\src\chats.rs, bin\mindoo.exe) sets S2T_ID, the chat's id. Without S2T_ID the mod does
// nothing.
//
// One chat, one recording. Each chat runs in a headless console (no window); the daemon holds Space in it
// (voice mode's hold-to-talk) while a tidydoo / markodoo dictation records, or for a recodoo session's voice.
// 1. Started: state\<id>.txt says status=ready, with the claude pid (the daemon attaches to its console).
// 2. Before recording, the daemon writes state\<id>.role: role=tidydoo, markodoo or recodoo (with session=, the
//    recodoo session's folder). (The names until 2026-11-28, tidy / synthesize / mindoo, still work.)
// 3. Recording ends: the daemon writes state\<id>.release. Claude Code sends the transcript by itself
//    (voice.autoSubmit, 3 words or more); a shorter one is taken from the box once it has been quiet 3 s.
// 4. The transcript, by role:
//    - tidydoo / markodoo: one completion (compose: $.model.complete with the menu's model / effort, else [tidydoo]
//      / [markodoo] in config.ini; prompts\tidydoo.md / markodoo.md as its system prompt; the selection as context),
//      written into out\clip-<id>.txt. (Until 2026-12-01 tidydoo was sent as "/speech2text-claude <transcript>" for
//      the skill.)
//    - recodoo: nothing is sent; the transcript as it grew in the box (interim) and the final one go into
//      <session>\voice\<id>.jsonl, which the recodoo processing reads.
//    The daemon picks up out\ files (clipboard, or the Obsidian marker).
// 5. Done (turn.complete, a result file, or the log written): /exit. Nothing dictated, or Esc: /exit too.
// The chat is hidden, where nobody could answer a permission question, so only what the skill needs is
// allowed (the skill, Read, its inline `cat`, Write into out\); everything else is refused.

// Mindoo's folder: the daemon passes it in MINDOO_ROOT (2026-12-03; until then C:/Users/Anon/speech2text-claude),
// else %LOCALAPPDATA%/Umodo/Mindoo, where install.ps1 puts it. Set at session.start.
let ROOT = ''
// The Rust daemon (2026-12-01) passes its folders in S2T_STATE / S2T_OUT (its --test instance uses others).
let STATE = ''
let OUT = ''
const WORD = 'speech2text-claude'
const MEMORY = 'voice-transcription-misspellings.md'
const MEMORY_PATH = `C:/Users/Anon/.claude-c/projects/C--Users-Anon/memory/${MEMORY}`
const OLD_ROLES: Record<string, string> = { tidy: 'tidydoo', synthesize: 'markodoo', mindoo: 'recodoo' }
const QUIET_MS = 3000 // a short dictation is sent once the prompt has not changed for this long
const NOTHING_MS = 15000 // released and still an empty prompt: nothing was dictated

let id = '' // S2T_ID; '' outside the dictation chats
let pid = ''
let account = ''
let role = '' // tidydoo | markodoo | recodoo ('' until state\<id>.role is read)
let session = '' // recodoo: the session's folder
let chunk = ''
// The whole role file. From the Rust daemon (2026-12-01): engine=complete (tidydoo too is one $.model.complete),
// model, effort (the menu's sliders), context (a file: the selection copied at the start), dictation (its id),
// part_index (this chat's part: 0 first, more after pauses), park=1 (a pause: hand the transcript in as part
// <part_index> and wait for state\<id>.next: done / cancel / send), joined=1 (send: join parts 0..part_index).
let info: Record<string, string> = {}
let parked = false
let releasedAt = 0
let cancelled = false
let toSend = '' // a transcript waiting to go out
let submitted = false // a transcript was taken (sent, or about to be)
let submittedText = ''
let wrote = false // the result is in out\ (or the recodoo log is written)
let finished = false
let exitWanted = false
let exitRun = false
let lastChange = 0
let ticking = false
let testDone = false
// recodoo voice log: one JSON line per change of the box ({ms, k: characters kept, add: what follows}), then
// {ms, final}; rewritten whole at most once a second ($.fs has no append).
let vLines: string[] = []
let vLast = ''
let vDirty = false
let vWritten = 0

function fields(o: Record<string, string | number>): string {
  return Object.entries(o).map(([k, v]) => `${k}=${String(v).replace(/[\r\n]+/g, ' ')}`).join('\n') + '\n'
}

function parseFields(text: string): Record<string, string> {
  const out: Record<string, string> = {}
  for (const line of text.split(/\r?\n/)) {
    const i = line.indexOf('=')
    if (i > 0) out[line.slice(0, i).trim()] = line.slice(i + 1).trim()
  }
  return out
}

async function writeStatus($: any, status: string): Promise<void> {
  try {
    await $.fs.write(`${STATE}/${id}.txt`, fields({ status, pid, account, time: Date.now(), wrote: wrote ? 1 : 0, role }))
  } catch {}
}

// state\mod.log, one write at a time (each is a read and a rewrite).
let logChain: Promise<void> = Promise.resolve()
function log($: any, line: string): Promise<void> {
  logChain = logChain.then(() => appendLog($, line))
  return logChain
}

async function appendLog($: any, line: string): Promise<void> {
  try {
    const path = `${STATE}/mod.log`
    let prev = ''
    try {
      prev = await $.fs.read(path)
    } catch {}
    await $.fs.write(path, (prev + `${new Date().toISOString()} ${id} ${line}\n`).slice(-20000))
  } catch {}
}

function slashed(p: unknown): string {
  return typeof p === 'string' ? p.replace(/\\/g, '/').toLowerCase() : ''
}

// A file right inside out\ (the skill's result files).
function inOut(p: unknown): boolean {
  const s = slashed(p)
  return s.startsWith(OUT.toLowerCase() + '/') && !s.includes('/../') && !s.slice(OUT.length + 1).includes('/')
}

// state\<id>.role, written by the daemon before it records.
async function readRole($: any): Promise<string> {
  try {
    const r = parseFields(String(await $.fs.read(`${STATE}/${id}.role`)))
    if (r.role) {
      const named = OLD_ROLES[r.role] ?? r.role
      if (named !== role) void log($, `role ${named}${r.session ? ` (${r.session})` : ''}${r.model ? ` ${r.model} ${r.effort ?? ''}` : ''}`)
      role = named
      info = r
      session = (r.session ?? '').replace(/\\/g, '/')
      chunk = r.chunk ?? ''
    }
  } catch {}
  return role
}

// --- recodoo voice log ------------------------------------------------------------------------------------

function vRecord(text: string): void {
  if (text === vLast) return
  let k = 0
  while (k < text.length && k < vLast.length && text[k] === vLast[k]) k++
  vLines.push(JSON.stringify({ ms: Date.now(), k, add: text.slice(k) }))
  vLast = text
  vDirty = true
}

async function vFlush($: any, force = false): Promise<void> {
  if (!session || (!vDirty && !force) || (!force && Date.now() - vWritten < 1000)) return
  vDirty = false
  vWritten = Date.now()
  const head = JSON.stringify({ chat: id, account, chunk: +chunk || 0, written: vWritten })
  try {
    await $.fs.write(`${session}/voice/${id}.jsonl`, [head, ...vLines].join('\n') + '\n')
  } catch (err) {
    void log($, `voice log: ${String(err)}`)
  }
}

// --- the transcript ----------------------------------------------------------------------------------------

// Takes a transcript (from the box, a short dictation, a test) for the timer to hand on; the word itself,
// should it be on top already, comes off.
function take($: any, raw: string, origin: string): boolean {
  let body = raw.replace(/^\s+/, '')
  if (body.startsWith(WORD)) body = body.slice(WORD.length).replace(/^\s+/, '')
  body = body.replace(/\s+$/, '')
  if (!body || submitted) return false
  submitted = true
  submittedText = body
  toSend = body
  void writeStatus($, 'submitted')
  void log($, `took ${body.length} chars (${origin})`)
  return true
}

// The answer is in, or there was nothing to send: /exit from the timer (a hook the turn waits on may not
// run commands); the daemon ends the chat by force should that fail.
async function finish($: any, status: 'done' | 'nothing'): Promise<void> {
  if (finished) return
  finished = true
  if (role === 'recodoo') await vFlush($, true)
  await writeStatus($, status)
  exitWanted = true
}

async function rawFallback($: any, why: string): Promise<void> {
  try {
    await $.fs.write(`${OUT}/${id}-raw.txt`, submittedText)
  } catch {}
  void log($, `${why}: raw transcript handed over`)
  await finish($, 'done')
}

// A key of config.ini ([section] key=value; read each time), or dflt.
async function setting($: any, section: string, key: string, dflt: string): Promise<string> {
  try {
    let sec = ''
    for (const line of String(await $.fs.read(`${ROOT}/config.ini`)).split(/\r?\n/)) {
      const m = /^\s*\[(.+?)\]\s*$/.exec(line)
      if (m) {
        sec = m[1] ?? ''
        continue
      }
      const kv = /^\s*([^=;#\s][^=]*?)\s*=\s*([^;]*?)\s*(;.*)?$/.exec(line)
      if (kv && sec === section && kv[1] === key) return kv[2] || dflt
    }
  } catch {}
  return dflt
}

// tidydoo (with engine=complete, from the Rust daemon) and markodoo: one completion, no tools, with
// prompts\<kind>.md as the system prompt ({{MISSPELLINGS}} from the memory file). Model and effort: the menu's
// (role file), else config.ini's [<kind>] model / effort.
async function compose($: any, kind: string, text: string): Promise<void> {
  try {
    let rules = String(await $.fs.read(`${ROOT}/prompts/${kind}.md`))
    let memory = ''
    try {
      memory = String(await $.fs.read(MEMORY_PATH)).replace(/^---[\s\S]*?---\s*/, '')
    } catch {}
    rules = rules.replace('{{MISSPELLINGS}}', memory || '(none)')
    const t0 = Date.now()
    const model = info.model || (await setting($, kind, 'model', kind === 'markodoo' ? 'sonnet' : 'haiku'))
    const effort = info.effort || (await setting($, kind, 'effort', kind === 'markodoo' ? 'medium' : 'low'))
    let context = ''
    if (info.context) {
      try {
        context = String(await $.fs.read(info.context.replace(/\\/g, '/'))).trim()
      } catch {}
    }
    const prompt =
      (context
        ? 'Context: what the user had selected (and copied) when they started dictating. Use it only to understand ' +
          'what the dictation refers to and how names and terms are spelled. It is not part of the transcription; ' +
          "don't repeat it in the result.\n\n<context>\n" + context + '\n</context>\n\n'
        : '') + `The transcription:\n\n<transcription>\n${text}\n</transcription>`
    const r = await $.model.complete({ model, effort, maxTokens: 8000, timeoutMs: 180000, system: rules, prompt })
    if (!r.isAnswered || !String(r.text ?? '').trim()) {
      await rawFallback($, `${kind} failed (${r.reason ?? 'empty'}${r.status ? ` ${r.status}` : ''})`)
      return
    }
    await $.fs.write(`${OUT}/clip-${id}.txt`, String(r.text).trim() + '\n')
    wrote = true
    void log($, `${kind} (${model}, ${effort}${context ? `, context ${context.length} chars` : ''}): ${text.length} -> ${String(r.text).length} chars in ${((Date.now() - t0) / 1000).toFixed(1)} s`)
    await finish($, 'done')
  } catch (err) {
    await rawFallback($, `${kind}: ${String(err)}`)
  }
}

// A dictation's part file (written by the chat that recorded it, before a pause).
function partPath(k: number): string {
  return `${STATE}/${info.dictation}.part-${k}.txt`
}

// Parts 0..upto (inclusive) joined, waiting up to 20 s for chats still transcribing theirs.
async function joinParts($: any, upto: number): Promise<string> {
  const out: string[] = []
  for (let k = 0; k <= upto; k++) {
    const t0 = Date.now()
    while (!(await $.fs.exists(partPath(k))) && Date.now() - t0 < 20000) await new Promise((r) => setTimeout(r, 200))
    try {
      const t = String(await $.fs.read(partPath(k))).trim()
      if (t) out.push(t)
    } catch {
      void log($, `part ${k} of ${info.dictation} missing`)
    }
  }
  return out.join(' ')
}

// The transcript is in: what the role says.
async function handOn($: any, text: string): Promise<void> {
  await readRole($)
  if (role === 'recodoo') {
    vLines.push(JSON.stringify({ ms: Date.now(), final: text }))
    vDirty = true
    wrote = true
    void log($, `recodoo chunk ${chunk}: ${text.length} chars`)
    await finish($, 'done')
    return
  }
  const k = +(info.part_index || 0)
  if (info.park === '1') {
    // Paused: this chat's part, then wait for state\<id>.next (tick).
    try {
      await $.fs.write(partPath(k), text)
    } catch (err) {
      void log($, `part ${k}: ${String(err)}`)
    }
    parked = true
    await writeStatus($, 'parked')
    void log($, `parked: part ${k} of ${info.dictation} (${text.length} chars)`)
    return
  }
  let full = text
  if (info.joined === '1') full = await joinParts($, k)
  else if (k > 0) full = [await joinParts($, k - 1), text].filter((s) => s.trim()).join(' ')
  if (!full.trim()) {
    await finish($, 'nothing')
    return
  }
  submittedText = full
  if (role === 'markodoo' || info.engine === 'complete') {
    void compose($, role === 'markodoo' ? 'markodoo' : 'tidydoo', full)
    return
  }
  const args = full.replace(/\s*[\r\n]+\s*/g, ' ') // one line: the command's arguments
  // (A plugin's $.prompt.submit refuses a text starting with "/": a command goes through $.command.run.)
  await $.command.run({ command: WORD, args }).catch((err: unknown) => rawFallback($, `running /${WORD} failed: ${String(err)}`))
}

// A parked chat: state\<id>.next says what next (done: a later chat joins the parts; cancel; send: join them here).
async function parkedTick($: any): Promise<void> {
  const path = `${STATE}/${id}.next`
  if (!(await $.fs.exists(path))) return
  let what = ''
  try {
    what = String(await $.fs.read(path)).trim()
  } catch {}
  parked = false
  void log($, `parked chat told: ${what}`)
  if (what === 'send') {
    await readRole($)
    info.park = ''
    await handOn($, '')
  } else await finish($, what === 'cancel' ? 'nothing' : 'done')
}

async function tick($: any): Promise<void> {
  if (ticking) return
  ticking = true
  try {
    if (exitWanted) {
      if (!exitRun) {
        exitRun = true
        await $.command.run({ command: 'exit', args: '' }).catch((err: unknown) => log($, `/exit failed: ${String(err)}`))
      }
      return
    }
    if (role === 'recodoo') await vFlush($)
    if (toSend) {
      const text = toSend
      toSend = ''
      await handOn($, text)
      return
    }
    if (parked) {
      await parkedTick($)
      return
    }
    // A test can hand in text without voice: state\<id>.submit.
    if (!testDone && (await $.fs.exists(`${STATE}/${id}.submit`))) {
      testDone = true
      await readRole($)
      take($, String(await $.fs.read(`${STATE}/${id}.submit`)), 'state file')
      return
    }
    if (!releasedAt) {
      const path = `${STATE}/${id}.release`
      if (await $.fs.exists(path)) {
        let text = ''
        try {
          text = String(await $.fs.read(path))
        } catch {}
        cancelled = /^cancel=1$/m.test(text)
        releasedAt = Date.now()
        await readRole($)
        if (!submitted) await writeStatus($, cancelled ? 'cancelled' : 'released')
      }
      return
    }
    if (submitted || finished) return
    const box = await $.prompt.read()
    const now = Date.now()
    if (cancelled) {
      if (box.text) await $.prompt.fill({ text: '' })
      await finish($, 'nothing')
      return
    }
    if (box.text.trim() !== '') {
      // Under 3 words voice.autoSubmit leaves the transcript in the box: take it once it has settled.
      if (now - releasedAt >= QUIET_MS && now - lastChange >= QUIET_MS) {
        const text = box.text
        await $.prompt.fill({ text: '' })
        take($, text, 'short dictation')
      }
    } else if (now - releasedAt >= NOTHING_MS) {
      // Nothing dictated. A pause still hands in its (empty) part; a last chat still joins the parts before it.
      await readRole($)
      if (role !== 'recodoo' && (info.park === '1' || +(info.part_index || 0) > 0)) {
        submitted = true
        await handOn($, '')
      } else await finish($, 'nothing')
    }
  } catch (err) {
    void log($, `tick: ${String(err)}`)
  } finally {
    ticking = false
  }
}

export const register: Register = (on) => {
  on('session.start', async ($, e, next) => {
    const r = await next(e)
    id = ((await $.env.get('S2T_ID')) ?? '').trim()
    const rt = ((await $.env.get('MINDOO_ROOT')) ?? '').trim()
    const la = ((await $.env.get('LOCALAPPDATA')) ?? '').trim()
    ROOT = (rt || `${la}/Umodo/Mindoo`).replace(/\\/g, '/').replace(/\/+$/, '')
    STATE = `${ROOT}/state`
    OUT = `${ROOT}/out`
    const st = ((await $.env.get('S2T_STATE')) ?? '').trim()
    if (st) STATE = st.replace(/\\/g, '/')
    const ou = ((await $.env.get('S2T_OUT')) ?? '').trim()
    if (ou) OUT = ou.replace(/\\/g, '/')
    if (!/^[A-Za-z0-9_-]+$/.test(id) || !e.isInteractive) {
      id = ''
      return r
    }
    try {
      pid = (await $.process.hookEnv()).CLAUDE_PID ?? ''
    } catch {}
    account = (await $.env.get('S2T_ACCOUNT')) ?? ''
    await writeStatus($, 'ready')
    try {
      const names = (await $.command.list()).map((c: any) => c.name)
      void log($, `ready: pid ${pid}, account ${account}, model ${await $.session.model()}, session ${await $.session.id()}` +
        `${names.includes(WORD) ? '' : `, NO /${WORD} command`}${names.includes('mek-report') ? ', model-effort-keys loaded too' : ''}`)
    } catch {}
    $.clock.every(150, () => void tick($))
    return r
  })

  // Dictation writes the transcript into the box (an interim one first): the box's last change; in a recodoo
  // chat, the log of what was said when.
  on('prompt.change', async ($, e, next) => {
    if (id && !submitted) {
      lastChange = Date.now()
      if (!role) await readRole($)
      if (role === 'recodoo' && e.text) vRecord(e.text)
    }
    return next(e)
  })

  // A prompt from the box (voice.autoSubmit, or typed): dropped, and handed on by the timer.
  on('prompt.submit', async ($, e, next) => {
    if (!id || e.command || e.isMeta) return next(e)
    if (role === 'recodoo' && e.text) vRecord(e.text)
    if (!take($, e.text, `origin ${String((e.origin as any)?.kind)}`)) return next(e)
    return { drop: `taken by ${WORD}` }
  }).catch(($, e, next) => next(e))

  // The skill's result file: named after this chat (Haiku's "random" names repeat, and the Write tool won't
  // overwrite a file it hasn't read), and noted, so a turn that ends without one hands over the raw text.
  on('tool.call', { tool: 'Write' }, async ($, e, next) => {
    if (!id || !inOut(e.file_path)) return next(e)
    const r = await next({ ...e, file_path: `${OUT}/clip-${id}.txt`.replace(/\//g, '\\') })
    if ((r as any)?.deny === undefined) wrote = true
    return r
  }).catch(($, e, next) => (next.called ? next(e) : { deny: 'speech2text-claude: its Write hook failed.' }))

  on('turn.complete', async ($, e, next) => {
    const r = await next(e)
    if (id && e.agentId === undefined && submitted && !toSend && !finished && role !== 'markodoo' && role !== 'recodoo') {
      if (!wrote) {
        try {
          await $.fs.write(`${OUT}/${id}-raw.txt`, submittedText)
        } catch {}
        void log($, 'turn ended without a result file: raw transcript handed over')
        // What the model did instead, for state\mod.log (tool calls and their results, its text).
        try {
          const msgs = await $.session.messages({ last: 12 })
          if (!('deny' in msgs)) {
            for (const m of msgs as any[]) {
              const uses = (m.toolUses ?? [])
                .map((u: any) => `${u.name}(${JSON.stringify(u.input ?? {}).slice(0, 120)}) -> ${String(u.text ?? u.result ?? '').slice(0, 160)}`)
                .join(' | ')
              void log($, `  ${m.role}: ${String(m.text ?? '').replace(/\s+/g, ' ').slice(0, 200)}${uses ? ` [${uses}]` : ''}`)
            }
          }
        } catch {}
      } else void log($, 'answered')
      await finish($, 'done')
    }
    return r
  })

  // Hidden chat: allow what the skill needs, refuse the rest (an "ask" would wait forever).
  on('tool.check', async ($, e, next) => {
    if (!id) return next(e)
    const input: any = e.input ?? {}
    const allow = (reason: string) => ({ decision: 'allow' as const, reason })
    const deny = (reason: string) => ({ decision: 'deny' as const, reason })
    switch (e.tool) {
      case 'Skill':
        return String(input.skill ?? '').replace(/^\//, '') === WORD
          ? allow(`the ${WORD} chat runs its skill`)
          : deny(`Only the ${WORD} skill runs in this chat.`)
      case 'Read':
        return allow(`reading is harmless in the ${WORD} chat`)
      case 'Write':
        return inOut(input.file_path)
          ? allow(`the ${WORD} result file`)
          : deny(`In this chat, write only into ${OUT.replace(/\//g, '\\')}.`)
      case 'Bash': {
        const cmd = String(input.command ?? '').trim()
        return /^cat\s/.test(cmd) && cmd.includes(MEMORY) && !/[;&|`$<>]/.test(cmd)
          ? allow(`the ${WORD} skill reads the misspellings memory`)
          : deny(`No shell commands in the ${WORD} chat.`)
      }
      default:
        return deny(`The ${WORD} chat only tidies a transcription; ${e.tool} is not available here.`)
    }
  }).catch(() => ({ decision: 'deny' as const, reason: 'speech2text-claude: its permission guard failed.' }))

  // One dim line above the prompt, so the chat says what it is (seen only when reading its console).
  on('ui.render', { component: 'AbovePrompt' }, async ($, e, next) => {
    if (!id || e.props.hasSurvey || e.props.maxRows < 1) return next(e)
    const { Text } = $.ui.resolve(e)
    const acc = account ? ` (${account.toUpperCase()})` : ''
    return <Text dimColor>{`${WORD}${acc} · ${role || 'ready'} · hidden chat, held by the speech2text-claude daemon`}</Text>
  })
}
