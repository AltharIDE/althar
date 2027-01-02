/*
 * The spike's long conversation (docs/research/native-spike.md): a lead's thread on a task, with what the person asked,
 * what the agent said, the code it showed and the tools it ran, sixty turns of it. Made from a seeded generator, so
 * every run, and both apps, read the same 279 items, about 81,000 characters, in the shape of the spike's thread.json.
 * The agent's messages carry what an agent's markdown has: emphasis, code spans, lists and headings.
 */

export interface Said {
  readonly kind: 'user' | 'agent' | 'tool' | 'code'
  readonly text: string
}

const WORDS = (
  "the runtime keeps each task's folder while its lead works and lets it go once the task is settled so " +
  'a worker tears down what its setup started before the folder goes the window reads the thread in rounds ' +
  'and shows what changed at once while the store commits it in the background each press shows its result ' +
  'and nothing heavy runs on the thread that answers the person the adapter speaks ACP to the agent and the ' +
  'session keeps its own connection with its permissions its folder and its account'
).split(' ')

const CODE = [
  'export const keepSheetAWhile = (kept: BrowserWindow) => {',
  '  clearTimeout(sheetGoing)',
  '  sheetGoing = setTimeout(() => {',
  '    if (kept.isDestroyed() || kept.isVisible()) return',
  '    kept.destroy()',
  '  }, SHEET_KEPT)',
  '}',
  'const rows = yield* read(sql<Found>`SELECT id, title FROM tasks WHERE project_id = ${projectId}`)',
  "for (const row of rows) yield* moveTask(row.id, 'running', { by: 'lead' })",
  'if (drawnSheets.has(made)) open()',
  "else made.once('ready-to-show', open)",
]

const FILES = [
  'src/main/edge/edgeWindows.ts',
  'packages/runtime/src/sessions/state.ts',
  'apps/desktop/vite.node.config.ts',
  'packages/runtime/src/workspace/tasks/search.ts',
  'e2e/inTray.spec.ts',
]

/** The generator's seed: of those that give 279 items, as the spike's thread had, the closest to its 81,154 characters (81,243). */
const SEED = 192

/** Mulberry32: small, and the same on every machine. */
const generator = (seed: number) => {
  let state = seed >>> 0
  const next = () => {
    state = (state + 0x6d2b79f5) >>> 0
    let t = state
    t = Math.imul(t ^ (t >>> 15), t | 1)
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61)
    return ((t ^ (t >>> 14)) >>> 0) / 4_294_967_296
  }
  const between = (low: number, high: number) => low + Math.floor(next() * (high - low + 1))
  const pick = <T>(from: ReadonlyArray<T>): T => from[Math.floor(next() * from.length)] as T
  return { next, between, pick }
}

/** The conversation, from `seed`. */
export const conversation = (seed = SEED): ReadonlyArray<Said> => {
  const { next, between, pick } = generator(seed)
  const sentence = () => {
    const words = Array.from({ length: between(8, 24) }, () => pick(WORDS)).join(' ')
    return `${words.charAt(0).toUpperCase()}${words.slice(1)}.`
  }
  const paragraph = () => Array.from({ length: between(2, 5) }, sentence).join(' ')
  const items: Said[] = []
  for (let turn = 0; turn < 60; turn++) {
    items.push({ kind: 'user', text: paragraph() })
    for (let tool = between(1, 3); tool > 0; tool--)
      items.push({
        kind: 'tool',
        text: pick([
          'Ran `bun run check`',
          `Read ${pick(FILES)}`,
          `Edited ${pick(FILES)}  +${between(1, 40)} -${between(0, 20)}`,
          'Searched for keepCompiled',
        ]),
      })
    items.push({ kind: 'agent', text: Array.from({ length: between(1, 3) }, paragraph).join('\n\n') })
    if (next() < 0.6) items.push({ kind: 'code', text: Array.from({ length: between(6, 24) }, () => pick(CODE)).join('\n') })
  }
  return items
}

/** An agent's plain paragraphs, given what its markdown has, as the spike's seed gave them (the `i`th item). */
export const markdown = (text: string, i: number) => {
  const [first, ...rest] = text.split('. ')
  const lead = `**${first}.** ${rest.join('. ')}`.replace(/ the (\w+) /, ' the `$1` ')
  if (i % 5 === 0)
    return `### Where it stands\n\n${lead}\n\n- \`sessionConnections.ts\` starts one adapter per session\n- the window keeps **185 MB**\n- the runtime keeps *150 MB*`
  if (i % 3 === 0) return `${lead}\n\n1. Read it\n2. Measure it\n3. Say what it costs`
  return lead
}
