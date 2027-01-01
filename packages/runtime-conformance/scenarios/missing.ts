import { readFileSync } from 'node:fs'

import type { Scenario } from '../src/index'
import { programs } from './tools'
import { cardSaid, type Step } from './turns'

/*
 * Every call of the API asked of what isn't there, as the contract has it: each given no more than it must be, then all it
 * may be, each naming what no store holds; and each again in a project, on a task and on a thread there are, whatever else it
 * names still missing. What is held is that both runtimes say the same and leave the same: a call the contract gains is among
 * them from then on.
 */

type Json = Readonly<Record<string, unknown>>

interface Wire {
  readonly $defs: Readonly<Record<string, Json>>
  readonly rpcs: Readonly<Record<string, { readonly area: string; readonly kind: string; readonly payload: Json }>>
}

const wire = JSON.parse(readFileSync(new URL('../../contracts/api.schema.json', import.meta.url), 'utf8')) as Wire

/** What isn't asked here, and why. */
const LEFT_OUT = new Set([
  // Said on past the end of a scenario's step: each has scenarios of its own.
  ...Object.entries(wire.rpcs).flatMap(([call, { kind }]) => (kind === 'stream' ? [call] : [])),
  // A phone's own, made by the harness's phone (`enroll`).
  'EnrollApprover',
  // Over the network: the registry of agents, and an agent's download.
  'GetAgentCatalog',
  'InstallAgent',
])

/** Last of an area's, as what comes after would find nothing there. */
const LAST = ['RemoveRepository', 'StopTask', 'MarkDone', 'AbandonTask', 'ForgetConversation', 'RemoveProject']

/** What an id begins with, by the last word of its name. */
const KINDS: Readonly<Record<string, string>> = {
  project: 'proj',
  task: 'task',
  thread: 'thr',
  item: 'item',
  plan: 'plan',
  attention: 'attn',
  worker: 'wrk',
  account: 'acc',
  approver: 'apr',
  connection: 'conn',
  device: 'dev',
  automation: 'aut',
  canvas: 'canv',
  errand: 'errand',
}

/** The ids the contract takes only whole. */
const WHOLE = new Set(['apr', 'dev'])

/** What is no shape of its own: what the schema as it is written down doesn't say of a field, by the call's name or the field's. */
const SAID: Readonly<Record<string, unknown>> = {
  commit: 'a'.repeat(40),
  head: 'a'.repeat(40),
  digest: '0'.repeat(64),
  url: 'https://x.test/pull/1',
  before: '2026-11-01T00:00:00.000Z',
  path: 'x/one.md',
  publicKey: 'A'.repeat(43),
}

/**
 * The same, in one call: what the contract asks of a field there, which the schema as it is written down leaves out. One
 * undefined isn't said.
 */
const SAID_BY: Readonly<Record<string, Json>> = {
  ChangeAutomation: { at: '09:00' },
  MakeAutomation: { at: '09:00' },
  // Either what came before it, or what is new.
  GetCollections: { since: undefined, before: ['2026-11-01T00:00:00.000Z', 'item_missing'] },
  GetPairingStatus: { tokenHash: '0'.repeat(64) },
  IssueDevicePairing: { tokenHash: '0'.repeat(64) },
  ListClientDevices: { after: `dev_${'0'.repeat(32)}` },
  OpenTerminal: { id: 'term_missing' },
  SaveAcpConnection: { id: 'acp-missing' },
  OpenLaunchPreviewSocket: { projectId: `proj_${'0'.repeat(32)}`, id: `proc_${'0'.repeat(32)}` },
  ReadLaunchPreview: { projectId: `proj_${'0'.repeat(32)}`, id: `proc_${'0'.repeat(32)}` },
}

/** What a field is given: as little as it may be, or, `full`, all of it. */
const sample = (call: string, name: string, schema: Json, full: boolean, depth = 0): unknown => {
  const said = SAID_BY[call]
  if (said !== undefined && name in said) return said[name]
  if (typeof schema.$ref === 'string') return sample(call, name, wire.$defs[schema.$ref.split('/').at(-1) ?? ''] ?? {}, full, depth + 1)
  if (Array.isArray(schema.allOf) && schema.type === undefined)
    return sample(call, name, Object.assign({}, ...(schema.allOf as ReadonlyArray<Json>)) as Json, full, depth)
  const among = (schema.anyOf ?? schema.oneOf) as ReadonlyArray<Json> | undefined
  const shape = among?.find((one) => one.type !== 'null')
  if (shape !== undefined) return sample(call, name, shape, full, depth)
  if (Array.isArray(schema.enum)) return (schema.enum as ReadonlyArray<unknown>).at(full ? -1 : 0)
  switch (schema.type) {
    case 'object': {
      const required = (schema.required ?? []) as ReadonlyArray<string>
      return Object.fromEntries(
        Object.entries((schema.properties ?? {}) as Readonly<Record<string, Json>>).flatMap(([key, one]) =>
          (key !== 'commandId' || depth > 0) && (required.includes(key) || (full && depth < 4))
            ? [[key, sample(call, key, one, full, depth + 1)]]
            : [],
        ),
      )
    }
    case 'array':
      return full || schema.minItems !== undefined
        ? [sample(call, name.replace(/s$/, ''), (schema.items ?? {}) as Json, full, depth + 1)]
        : []
    case 'integer':
    case 'number':
      return Math.max(1, Number(schema.minimum ?? 1))
    case 'boolean':
      return full
    case 'string':
      return text(name, schema, full)
    default:
      return {}
  }
}

const text = (name: string, { pattern }: Json, full: boolean) => {
  const hex = /^\^(\w+_)?\[(?:a-f0-9|0-9a-f)\]\{(\d+)\}\$$/.exec(typeof pattern === 'string' ? pattern : '')
  if (hex !== null) return `${hex[1] ?? ''}${'0'.repeat(Number(hex[2]))}`
  const [, kind] = /([A-Z]?[a-z]+)Id$/.exec(name) ?? []
  // As the store would have it, and as nothing would.
  if (kind !== undefined) {
    const begun = KINDS[kind.toLowerCase()] ?? kind.toLowerCase()
    return `${begun}_${full || WHOLE.has(begun) ? '0'.repeat(32) : 'missing'}`
  }
  return SAID[name] ?? (full ? ' Words ' : 'words')
}

/** `given` in a project, on a task and on a thread there are. */
const there = (given: unknown): unknown => {
  if (Array.isArray(given)) return given.map(there)
  if (typeof given !== 'object' || given === null) return given
  const named: Json = {
    projectId: '$listed.projects.1.id',
    taskId: '$board.tasks.0.taskId',
    threadId: '$board.tasks.0.threadId',
  }
  return Object.fromEntries(
    Object.entries(given).map(([key, one]) => [key, key in named && typeof one === 'string' ? named[key] : there(one)]),
  )
}

const distinct = (steps: ReadonlyArray<Step>) => [...new Map(steps.map((step) => [JSON.stringify(step), step])).values()]

const calls = Object.entries(wire.rpcs)
  .filter(([call]) => !LEFT_OUT.has(call))
  .toSorted(([one], [other]) => LAST.indexOf(one) - LAST.indexOf(other))

export const missing: ReadonlyArray<Scenario> = [...new Set(calls.map(([, { area }]) => area))].toSorted().map((area) => {
  const asked = calls.flatMap(([call, { area: of, payload }]) =>
    of !== area ? [] : [false, true].map((full) => ({ call, with: sample(call, '', payload, full) as Json, either: true }) as Step),
  )
  return {
    name: `each call about ${area} asked of what isn’t there, then in a project and on a task there are`,
    seed: 'opened',
    // None of the person's own agents here is asked about its servers.
    folders: programs,
    steps: distinct([{ call: 'ListProjects', keep: 'listed' }, ...cardSaid, ...asked, ...asked.map((step) => there(step) as Step)]),
  }
})
