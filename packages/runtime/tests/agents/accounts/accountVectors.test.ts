import { existsSync, lstatSync, readdirSync, readlinkSync } from 'node:fs'
import { join } from 'node:path'

import { vectors } from '@althar/testing/vectors'
import { afterAll, describe, it } from '@effect/vitest'
import { Effect, Layer } from 'effect'
import { SqlClient } from 'effect/sql'
import { TestClock } from 'effect/testing'

import { Accounts, lineWith } from '../../../src/agents/accounts/accounts'
import { Copilot } from '../../../src/agents/accounts/copilot'
import { endingOf, type Warned, warnedOf, warning } from '../../../src/agents/accounts/signInEnding'
import { anyOf, latestRefusals } from '../../../src/agents/accounts/signIns'
import { Secrets } from '../../../src/connections/secrets'
import { codeOf } from '../../../src/kit/errors/errorCodes'
import { DEVICE, type Ground, overGround, STARTS } from '../../support/agentVectors'

/*
 * An agent's accounts, step by step, for the Rust to do the same (apps/runtime/crates/place/tests/agents/accounts.rs), and what
 * its sign-ins and their endings come to.
 */

const { vector, kept } = vectors(new URL('../../../../../apps/runtime/crates/place/tests/vectors/accounts.json', import.meta.url))

/** What is done: an account named by its place among all there ever were, removed ones too, in the order they were made. */
type Step =
  | readonly ['of', string]
  | readonly ['add', { readonly agentId: string; readonly name: string; readonly folder?: string }]
  | readonly ['rename', number, string]
  | readonly ['remove', number, boolean]
  | readonly ['signOut', number]
  | readonly ['order', string, ReadonlyArray<number>]
  | readonly ['found', string]
  | readonly ['login', number, string | null]
  | readonly ['env', number]
  | readonly ['prepare', number]
  | readonly ['advance', number]

/** What is under a folder: each entry's path, and where a link goes. */
const tree = (folder: string, at = ''): ReadonlyArray<string> =>
  !existsSync(join(folder, at))
    ? []
    : readdirSync(join(folder, at))
        .sort()
        .flatMap((name) => {
          const path = at === '' ? name : `${at}/${name}`
          const stat = lstatSync(join(folder, path))
          if (stat.isSymbolicLink()) return [`${path} -> ${readlinkSync(join(folder, path))}`]
          return stat.isDirectory() ? [`${path}/`, ...tree(folder, path)] : [path]
        })

const take = (step: Step, folder: string) =>
  Effect.gen(function* () {
    const accounts = yield* Accounts
    const sql = yield* SqlClient.SqlClient
    const placed = (path: string) => path.replaceAll('$FOLDER', folder)
    const ids = (yield* sql<{ id: string }>`SELECT id FROM agent_accounts ORDER BY rowid`).map((row) => row.id)
    const id = (n: number) => ids[n] ?? 'acc_missing'
    switch (step[0]) {
      case 'of':
        return yield* accounts.of(step[1])
      case 'add':
        return yield* accounts.add({ ...step[1], ...(step[1].folder === undefined ? {} : { folder: placed(step[1].folder) }) })
      case 'rename':
        return yield* accounts.rename(id(step[1]), step[2])
      case 'remove':
        return yield* accounts.remove(id(step[1]), { anyway: step[2] })
      case 'signOut':
        return yield* accounts.signOut(id(step[1]))
      case 'order':
        return yield* accounts.order(step[1], step[2].map(id))
      case 'found':
        return yield* accounts.found(step[1])
      case 'login':
        return yield* accounts.login(id(step[1]), step[2] ?? undefined)
      case 'env':
        return accounts.env(yield* accounts.get(id(step[1])))
      case 'prepare':
        return yield* accounts.prepare(yield* accounts.get(id(step[1])))
      case 'advance':
        return yield* TestClock.adjust(step[1])
    }
  }).pipe(
    Effect.map((gave) => ({ gave: gave ?? null })),
    Effect.catch((error) => Effect.succeed({ refused: codeOf(error) ?? String(error) })),
  )

const rows = Effect.gen(function* () {
  const sql = yield* SqlClient.SqlClient
  return {
    accounts: yield* sql.unsafe(
      'SELECT id, agent_id, name, home, position, adopted_from, removed_at, revision, created_at FROM agent_accounts ORDER BY rowid',
    ).values,
    settings: yield* sql.unsafe('SELECT key, value, updated_at FROM settings ORDER BY key').values,
    facts: yield* sql.unsafe('SELECT type, aggregate_id, aggregate_revision, payload, actor_id FROM record_events ORDER BY sequence')
      .values,
    principals: yield* sql.unsafe('SELECT id, account_id FROM principals ORDER BY id').values,
    feed: yield* sql.unsafe('SELECT aggregate_type, aggregate_id, aggregate_revision FROM change_log ORDER BY cursor').values,
  }
})

const case_ = (name: string, ground: Ground, steps: ReadonlyArray<Step>) =>
  it.effect(name, () =>
    Effect.gen(function* () {
      const output = yield* overGround(ground, (folder) =>
        Effect.gen(function* () {
          const each: Array<unknown> = []
          for (const step of steps) each.push(yield* take(step, folder))
          return { steps: each, rows: yield* rows, tree: tree(join(folder, 'accounts')) }
        }).pipe(Effect.provide(Accounts.layer.pipe(Layer.provide(Copilot.layer().pipe(Layer.provide(Secrets.memory())))))),
      )
      vector(name, { ground, steps }, output)
    }),
  )

/** A home of Codex's with what it shares and what it keeps, and one of Claude Code's. */
const HOMES = {
  'home/.codex/config.toml': 'model = "one"',
  'home/.codex/auth.json': '{}',
  'home/.codex/skills/one/SKILL.md': 'one',
  'home/.claude/settings.json': '{}',
  'home/.claude/skills/review/SKILL.md': 'review',
  'home/.claude/projects/kept': '',
} as const

const signsOut = '#!/bin/sh\nexit 0\n'
const refuses = '#!/bin/sh\nexit 3\n'

describe.skipIf(process.platform === 'win32')('accounts, as vectors', () => {
  afterAll(kept)

  case_(
    'an agent has its usual account from the first time it is asked for, and only once',
    {
      files: HOMES,
      seed: [
        `INSERT INTO principals (id, agent_id, device_id, subject_hint, auth_mode, observed_at)
      VALUES ('prin_00000000000000000000000000000001', 'codex', '${DEVICE}', 'someone', 'unknown', '2026-11-01T09:00:00.000Z')`,
      ],
    },
    [
      ['of', 'codex'],
      ['of', 'codex'],
      ['env', 0],
      ['login', 0, null],
      ['of', 'no-such-agent'],
    ],
  )

  case_('accounts added, named, ordered and removed with their folders', { files: { ...HOMES, 'bin/codex': signsOut } }, [
    ['add', { agentId: 'codex', name: '  Work ’  ' }],
    ['add', { agentId: 'codex', name: 'Third' }],
    ['add', { agentId: 'codex', name: ' \u00a0 ' }],
    ['add', { agentId: 'no-such-agent', name: 'x' }],
    ['of', 'codex'],
    ['env', 1],
    ['login', 1, null],
    ['login', 1, 'github.com'],
    ['advance', 1000],
    ['rename', 1, ' Work ’ '],
    ['rename', 1, 'Ours'],
    ['rename', 1, ''],
    ['rename', 9, 'x'],
    ['order', 'codex', [2, 9, 0]],
    ['order', 'codex', [2, 0]],
    ['signOut', 1],
    ['remove', 1, false],
    ['remove', 1, false],
    ['advance', 1000],
    ['remove', 0, false],
    ['of', 'codex'],
    ['found', 'codex'],
    ['add', { agentId: 'codex', name: 'whatever', folder: '$FOLDER/home/.codex' }],
    ['add', { agentId: 'codex', name: 'again', folder: '$FOLDER/home/.codex' }],
    ['of', 'codex'],
  ])

  case_('an account whose agent doesn’t sign it out stays, unless it goes anyway', { files: { ...HOMES, 'bin/codex': refuses } }, [
    ['add', { agentId: 'codex', name: 'Work' }],
    ['signOut', 0],
    ['signOut', 1],
    ['remove', 1, false],
    ['of', 'codex'],
    ['remove', 1, true],
    ['of', 'codex'],
  ])

  case_(
    'folders switchers keep accounts in are found, and one adopted is that tool’s',
    {
      files: {
        ...HOMES,
        'home/.codex-work/auth.json': '{}',
        'home/.codex-play': null,
        'home/.codex-file': 'not a folder',
        'home/.codex-link': '-> home/.codex-play',
        'home/.codex-gone': '-> home/nowhere',
        'home/.claude-swap-backup': null,
        'home/.claude-two': null,
        'home/.config/claude-profiles/three': null,
        'elsewhere/mine': null,
        'elsewhere/linked': '-> elsewhere/mine',
      },
    },
    [
      ['found', 'codex'],
      ['found', 'claude-code'],
      ['found', 'no-such-agent'],
      ['add', { agentId: 'codex', name: 'Switched', folder: '$FOLDER/home/.codex-work' }],
      ['add', { agentId: 'codex', name: 'Mine', folder: '$FOLDER/elsewhere/mine' }],
      ['add', { agentId: 'codex', name: 'Again', folder: '$FOLDER/elsewhere/linked' }],
      ['add', { agentId: 'codex', name: 'Usual', folder: '$FOLDER/home/.codex' }],
      ['add', { agentId: 'codex', name: 'None', folder: '$FOLDER/home/nowhere' }],
      ['add', { agentId: 'codex', name: 'File', folder: '$FOLDER/home/.codex-file' }],
      ['found', 'codex'],
      ['env', 1],
      ['remove', 1, false],
      ['of', 'codex'],
      ['found', 'codex'],
    ],
  )

  case_(
    'what comes to the usual folder later is linked in too, and skills one by one where the home has its own',
    {
      files: { ...HOMES, 'accounts/acc_00000000000000000000000000000001/skills/own/SKILL.md': 'own' },
      seed: [
        `INSERT INTO agent_accounts (id, agent_id, device_id, name, home, position, created_at) VALUES
        ('acc_00000000000000000000000000000001', 'claude-code', '${DEVICE}', 'Work', '$FOLDER/accounts/acc_00000000000000000000000000000001', 0, '2026-11-01T09:00:00.000Z')`,
      ],
    },
    [
      ['prepare', 0],
      ['prepare', 0],
      ['login', 0, null],
    ],
  )

  case_(
    'Althar’s own Copilot keeps each account in a home of its own',
    {
      files: HOMES,
      seed: [
        `INSERT INTO agent_accounts (id, agent_id, device_id, name, home, position, created_at) VALUES
      ('acc_00000000000000000000000000000001', 'copilot-direct', '${DEVICE}', 'Earlier', NULL, 0, '2026-11-01T09:00:00.000Z')`,
      ],
    },
    [
      ['of', 'copilot-direct'],
      ['env', 0],
      ['login', 0, null],
      ['signOut', 0],
      ['add', { agentId: 'copilot-direct', name: 'Two' }],
      ['prepare', 1],
      ['remove', 0, false],
      ['remove', 1, false],
      ['of', 'copilot-direct'],
    ],
  )

  case_(
    'Copilot CLI signs in at the host the person names, which is kept for it',
    { files: HOMES, env: { GH_HOST: 'first.halyard.dev' } },
    [
      ['of', 'copilot'],
      ['login', 0, null],
      ['login', 0, 'http://no.halyard.dev'],
      ['login', 0, ' https://GitHub.Halyard.dev/ '],
      ['env', 0],
      ['of', 'copilot'],
      ['add', { agentId: 'copilot', name: 'Two' }],
      ['remove', 0, false],
      ['of', 'copilot'],
      ['add', { agentId: 'copilot', name: 'Back' }],
    ],
  )

  case_('an older OpenCode signs in with its own line', { files: { ...HOMES, 'bin/opencode': '#!/bin/sh\necho 1.4.2\n' } }, [
    ['of', 'opencode'],
    ['login', 0, null],
  ])
  case_('a newer OpenCode signs in with the usual line', { files: { ...HOMES, 'bin/opencode': '#!/bin/sh\necho 2.0.1\n' } }, [
    ['of', 'opencode'],
    ['login', 0, null],
  ])

  case_(
    'with nowhere to make a folder, only one another tool made is added',
    { files: { ...HOMES, 'elsewhere/mine': null }, noRoot: true },
    [
      ['add', { agentId: 'codex', name: 'Work' }],
      ['add', { agentId: 'codex', name: 'Mine', folder: '$FOLDER/elsewhere/mine' }],
      ['of', 'antigravity'],
      ['login', 2, null],
    ],
  )

  it('says what sign-ins come to, and when their endings are warned of', () => {
    for (const statuses of [[], ['signed_in', 'unknown'], ['signed_out', 'unknown'], ['signed_out', 'signed_out']] as const)
      vector(`any of ${statuses.join(', ')}`, { anyOf: statuses }, anyOf(statuses))
    const turn = (model: string, endedAt: string, errorClass: string | null) => ({ model, endedAt, errorClass })
    const turns = [
      turn('openai/gpt', '3', 'auth_required'),
      turn('plain', '2', 'auth_required'),
      turn('xai/grok', '2', null),
      turn('openai/gpt', '1', null),
      turn('xai/grok', '1', 'auth_required'),
    ]
    vector('the latest refusals', { turns }, [...latestRefusals(turns, (model) => (model.includes('/') ? model.split('/')[0] : undefined))])
    const day = 24 * 60 * 60 * 1000
    const ends = new Date(STARTS).toISOString()
    const aside = (endsAt: string, dismissed: Warned['dismissed']): Warned => ({ endsAt, dismissed })
    for (const left of [6 * day + 1, 6 * day, 3 * day + 1, 3 * day, 1, 0, -day])
      for (const signedOut of [false, true])
        for (const warned of [undefined, aside(ends, 'soon'), aside(ends, 'last'), aside(ends, 'ended'), aside('another', 'ended')])
          vector(
            `an ending with ${left} left${signedOut ? ', signed out' : ''}, put aside ${JSON.stringify(warned)}`,
            {
              endsAt: ends,
              now: STARTS - left,
              signedOut,
              warned,
            },
            { ending: endingOf(ends, STARTS - left, signedOut), warning: warning(ends, warned, STARTS - left, signedOut) },
          )
    for (const endsAt of [undefined, 'soon'])
      vector(
        `an ending of ${String(endsAt)}`,
        { endsAt, now: STARTS, signedOut: true },
        {
          ending: endingOf(endsAt, STARTS, true),
          warning: warning(endsAt, undefined, STARTS, true),
        },
      )
    for (const value of [
      undefined,
      '',
      'null',
      '[]',
      '{"dismissed":"last"}',
      '{"endsAt":3,"dismissed":true}',
      '{"endsAt":"x","dismissed":true}',
      '{"endsAt":"x","dismissed":false}',
      '{"endsAt":"x","dismissed":"later"}',
      '{"endsAt":"x","dismissed":"last"}',
    ])
      vector(`a warning kept as ${String(value)}`, { value }, warnedOf(value) ?? null)
    for (const platform of ['linux', 'win32'] as const)
      vector(`a line on ${platform}`, { platform }, lineWith('CODEX_HOME', "/a b/it's", 'codex login', platform))
  })
})
