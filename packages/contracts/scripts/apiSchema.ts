import { Context, Schema, SchemaAST, SchemaRepresentation } from 'effect'
import { RpcSchema } from 'effect/rpc'

import * as accounts from '../src/api/accounts'
import * as approvals from '../src/api/approvals'
import * as attention from '../src/api/attention'
import * as automations from '../src/api/automations'
import * as canvases from '../src/api/canvases'
import * as changes from '../src/api/changes'
import * as cloud from '../src/api/cloud'
import * as collections from '../src/api/collections'
import * as connections from '../src/api/connections'
import * as coordinator from '../src/api/coordinator'
import * as devices from '../src/api/devices'
import * as folders from '../src/api/folders'
import * as launches from '../src/api/launches'
import * as models from '../src/api/models'
import * as plans from '../src/api/plans'
import * as projects from '../src/api/projects'
import * as reviews from '../src/api/reviews'
import * as search from '../src/api/search'
import * as sessions from '../src/api/sessions'
import * as settings from '../src/api/settings'
import * as skills from '../src/api/skills'
import * as tasks from '../src/api/tasks'
import * as threads from '../src/api/threads'
import * as tools from '../src/api/tools'
import * as workers from '../src/api/workers'
import * as workspace from '../src/api/workspace'
import * as contracts from '../src/index'

/*
 * The wire as this contract has it, for api.schema.json: every call, command
 * and stream, its area (the module of src/api/ it is made in, as the runtime
 * splits its handlers and a Rust server has a trait for each), its rules
 * (whether a socket may make it, whether only the person's own clients may,
 * whether only a window on its own computer may, the lane it runs in), and its
 * payload, success
 * and error as JSON Schema of what crosses (Effect's, of each
 * schema's JSON form). A schema the package exports is a definition under its
 * name, the first by name where it has several, so a change to it shows once.
 *
 * `bun run snapshot` writes it, and tests/protocol/apiSchema.test.ts fails while the
 * file differs from it: a change to the file is a change to the wire, which
 * review approves.
 */

const byName = ([a]: readonly [string, unknown], [b]: readonly [string, unknown]) => (a < b ? -1 : a > b ? 1 : 0)

/** Every key in order, at every depth, so the file says the same whatever order the code declares things in. */
const sorted = (value: unknown): unknown =>
  Array.isArray(value)
    ? value.map(sorted)
    : typeof value === 'object' && value !== null
      ? Object.fromEntries(
          Object.entries(value)
            .toSorted(byName)
            .map(([key, inner]) => [key, sorted(inner)]),
        )
      : value

/** A stream; a command, which carries the client's id for it; or a call. */
const kindOf = (rpc: { readonly successSchema: Schema.Top; readonly annotations: Context.Context<never> }) => {
  if (RpcSchema.isStreamSchema(rpc.successSchema)) return 'stream'
  return Context.get(rpc.annotations, contracts.IsCommand) ? 'command' : 'call'
}

/**
 * The API's areas, each a module of src/api/ with the groups of its calls: what the runtime's handlers are split by
 * (`packages/runtime/src/api/<area>.ts`), and a Rust server's traits (`packages/contracts/rust`). A module added there
 * is added here, or its calls have no area and the snapshot isn't written.
 */
export const AREAS: Readonly<Record<string, Readonly<Record<string, unknown>>>> = {
  accounts,
  approvals,
  attention,
  automations,
  canvases,
  changes,
  cloud,
  collections,
  connections,
  coordinator,
  devices,
  folders,
  launches,
  models,
  plans,
  projects,
  reviews,
  search,
  sessions,
  settings,
  skills,
  tasks,
  threads,
  tools,
  workers,
  workspace,
}

/** An RPC group, as `RpcGroup.make` makes one: a function with its calls by name. */
const isGroup = (value: unknown): value is { readonly requests: ReadonlyMap<string, unknown> } =>
  (typeof value === 'function' || (typeof value === 'object' && value !== null)) && 'requests' in value && value.requests instanceof Map

/** Each call's area, by its name: the module whose group has it. */
export const areas = (): ReadonlyMap<string, string> => {
  const found = new Map<string, string>()
  for (const [area, module] of Object.entries(AREAS))
    for (const value of new Set(Object.values(module)))
      if (isGroup(value))
        for (const tag of value.requests.keys()) {
          const already = found.get(tag)
          if (already !== undefined && already !== area) throw new Error(`${tag} is in two areas: ${already} and ${area}`)
          found.set(tag, area)
        }
  return found
}

/** The wire, as the object api.schema.json holds. */
export const apiSchema = (): unknown => {
  const names = new Map<SchemaAST.AST, string>()
  for (const [name, value] of Object.entries(contracts).toSorted(byName)) {
    if (!Schema.isSchema(value)) continue
    for (const ast of [value.ast, Schema.toCodecJson(value).ast]) if (!names.has(ast)) names.set(ast, name)
  }
  const rpcs = [...contracts.Api.requests.values()].toSorted((a, b) => byName([a._tag, a], [b._tag, b]))
  const roots = rpcs.flatMap((rpc) => {
    const streamed = RpcSchema.isStreamSchema(rpc.successSchema) ? rpc.successSchema : undefined
    return [rpc.payloadSchema, streamed?.success ?? rpc.successSchema, streamed?.error ?? rpc.errorSchema].map(
      (schema) => Schema.toCodecJson(schema).ast,
    )
  })
  const [first, ...rest] = roots
  if (first === undefined) throw new Error('The API has no calls.')
  const areaOf = areas()
  const unplaced = rpcs.filter((rpc) => !areaOf.has(rpc._tag)).map((rpc) => rpc._tag)
  if (unplaced.length > 0) throw new Error(`Calls in no area of src/api/ that AREAS lists: ${unplaced.join(', ')}`)
  const document = SchemaRepresentation.toJsonSchemaMultiDocument(
    SchemaRepresentation.toRepresentations([first, ...rest], {
      referencePolicy: ({ ast, identifier }) => names.get(ast) ?? identifier,
    }),
  )
  return sorted({
    $schema: 'https://json-schema.org/draft/2020-12/schema',
    apiVersion: contracts.API_VERSION,
    rpcs: Object.fromEntries(
      rpcs.map((rpc, at) => [
        rpc._tag,
        {
          area: areaOf.get(rpc._tag),
          kind: kindOf(rpc),
          socket: Context.get(rpc.annotations, contracts.SocketAllowed),
          admin: Context.get(rpc.annotations, contracts.AdminOnly),
          here: Context.get(rpc.annotations, contracts.HereOnly),
          lane: Context.get(rpc.annotations, contracts.Lane),
          payload: document.schemas[3 * at],
          success: document.schemas[3 * at + 1],
          error: document.schemas[3 * at + 2],
        },
      ]),
    ),
    $defs: document.definitions,
  })
}
