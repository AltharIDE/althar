import { mkdirSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs'
import { createRequire } from 'node:module'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { afterEach, assert, describe, it, vi } from '@effect/vitest'

import { childEnvironment } from '../../src/processes/process'
import { ACP_PROFILES, externalDefinition } from '../../src/registry/catalog'
import {
  type AgentDefinition,
  type AgentId,
  agents,
  agentsSending,
  type LaunchSpec,
  TELEMETRY_VARIABLES,
} from '../../src/registry/registry'
import { asksNotToBeTracked, canTurnOff, DO_NOT_TRACK } from '../../src/registry/telemetry'

/*
 * Every agent's telemetry, at every way its entry starts it (docs/decisions/agents.md, "Agents' telemetry"): off unless
 * the person turned it on, and the person's own opt-outs kept either way. The tables are typed by the registry's own
 * types, so an agent added later, or another way to start one, doesn't compile until it says how it stands here.
 */

type Make = (node: string) => LaunchSpec
type Starts<T> = {
  [Key in keyof T]-?: [Extract<NonNullable<T[Key]>, Make | { readonly run: Make }>] extends [never] ? never : Key
}[keyof T]

const run = (one: { readonly run: Make } | { readonly kind: 'copilot-device' } | undefined) =>
  one !== undefined && 'run' in one ? one.run : undefined
const ITS_OWN: Record<Starts<AgentDefinition>, (one: AgentDefinition) => Make | undefined> = {
  launch: (one) => one.launch,
  version: (one) => one.version,
  usage: (one) => run(one.usage),
  usageLimits: (one) => one.usageLimits,
}
const ITS_SIGN_IN: Record<Starts<AgentDefinition['signIn']>, (one: AgentDefinition['signIn']) => Make | undefined> = {
  status: (one) => one.status,
  statusFallback: (one) => one.statusFallback,
  credentials: (one) => one.credentials,
  inApp: (one) => run(one.inApp),
  logout: (one) => run(one.logout),
}

/** Each way the agent's entry starts it, by name. */
const startsOf = (one: AgentDefinition): ReadonlyArray<readonly [string, LaunchSpec]> =>
  [
    ...Object.entries(ITS_OWN).map(([name, make]) => [name, make(one)] as const),
    ...Object.entries(ITS_SIGN_IN).map(([name, make]) => [`signIn.${name}`, make(one.signIn)] as const),
  ].flatMap(([name, make]) => (make === undefined ? [] : [[name, make('node')] as const]))

type Off = Readonly<Record<string, string>> | 'analytics' | 'none_sent' | 'no_known_way'
/** What turns each agent's off: its variables, Codex's `analytics.enabled`, nothing to turn off, or no way Althar knows. */
const OFF: Record<AgentId, Off> = {
  'claude-code': { DISABLE_TELEMETRY: '1', DISABLE_ERROR_REPORTING: '1', CLAUDE_CODE_DISABLE_FEEDBACK_SURVEY: '1' },
  codex: 'analytics',
  'copilot-direct': 'none_sent',
  opencode: 'none_sent',
  copilot: { COPILOT_TELEMETRY_DISABLED: 'true' },
  junie: { JUNIE_SHARE_ANONYMOUS_STATISTICS: 'false' },
  grok: { GROK_TELEMETRY_ENABLED: 'false', GROK_TELEMETRY_TRACE_UPLOAD: 'false', GROK_ERROR_REPORTING: 'false' },
  kimi: { KIMI_DISABLE_TELEMETRY: '1' },
  'mistral-vibe': { VIBE_ENABLE_TELEMETRY: 'false' },
  'qwen-code': { QWEN_USAGE_STATISTICS_ENABLED: 'false', QWEN_TELEMETRY_ENABLED: 'false' },
  antigravity: 'no_known_way',
}
const analyticsOf = (spec: LaunchSpec): unknown =>
  spec.command === 'codex'
    ? spec.args.join(' ').startsWith('-c analytics.enabled=false ')
      ? false
      : undefined
    : (JSON.parse(spec.env?.CODEX_CONFIG ?? '{}') as Readonly<Record<string, unknown>>)['analytics.enabled']

afterEach(() => vi.unstubAllEnvs())

describe('the telemetry of each agent', () => {
  for (const [id, off] of Object.entries(OFF) as ReadonlyArray<[AgentId, Off]>)
    describe(id, () => {
      it('is off at each way it is started', () => {
        const definition = agents[id]
        const kind = typeof off === 'string' && off !== 'analytics' ? off : 'switched'
        assert.strictEqual(definition.strategy.telemetry.kind, kind)
        assert.notStrictEqual(definition.strategy.telemetry.how, '')
        // The one Althar runs itself starts no process.
        if (definition.native !== undefined) return
        const starts = startsOf(definition)
        assert.isAbove(starts.length, 0)
        for (const [name, spec] of starts)
          if (off === 'analytics') assert.strictEqual(analyticsOf(spec), false, name)
          else if (off === 'no_known_way') assert.strictEqual(spec.env?.[DO_NOT_TRACK], '1', name)
          else if (off !== 'none_sent') assert.deepInclude(spec.env, off, name)
      })

      it('is on only where the person turned it on, from the next start', () => {
        let on = true
        const definition = agentsSending(() => on)[id]
        if (definition.native !== undefined) return
        for (const [name, spec] of startsOf(definition)) {
          for (const variable of TELEMETRY_VARIABLES) assert.isUndefined(spec.env?.[variable], `${name}: ${variable}`)
          if (id === 'codex') assert.isUndefined(analyticsOf(spec), name)
        }
        on = false
        assert.deepStrictEqual(startsOf(definition), startsOf(agents[id]))
      })

      it('keeps the person’s own opt-out while it is on, and turns on by nothing inherited while it is off', () => {
        if (typeof off === 'string') return
        const on = agentsSending(() => true)[id]
        for (const [name, value] of Object.entries(off)) vi.stubEnv(name, value)
        for (const [name, spec] of startsOf(on)) assert.deepInclude(childEnvironment(spec), off, name)
        for (const [name, value] of Object.entries(off)) vi.stubEnv(name, value === 'false' ? 'true' : '')
        for (const [name, spec] of startsOf(agents[id])) assert.deepInclude(childEnvironment(spec), off, name)
      })
    })

  it('passes DO_NOT_TRACK on to every agent, and takes it as asking', () => {
    vi.stubEnv(DO_NOT_TRACK, '1')
    for (const definition of Object.values(agentsSending(() => true)))
      if (definition.native === undefined) assert.strictEqual(childEnvironment(definition.launch('node'))[DO_NOT_TRACK], '1', definition.id)
    for (const value of ['1', 'true', 'yes']) assert.isTrue(asksNotToBeTracked({ DO_NOT_TRACK: value }), value)
    for (const value of [undefined, '', '0', 'false']) assert.isFalse(asksNotToBeTracked({ DO_NOT_TRACK: value }), String(value))
  })

  it('names each agent the person connects as one Althar knows a way for, or none', () => {
    const connected = (registryId: string | null) =>
      externalDefinition({
        id: 'acp-one',
        name: 'One',
        command: 'one',
        args: ['acp'],
        mode: 'default',
        readerMode: 'default',
        modeOption: 'mode',
        modelOption: 'model',
        effortOption: null,
        held: { OWN: 'kept' },
        registryId,
        registryVersion: null,
      })
    const how = Object.fromEntries(
      [...ACP_PROFILES.map((profile) => profile.id as string), 'cline', 'an-agent-of-tomorrow'].map((id) => [
        id,
        connected(id).strategy.telemetry.kind,
      ]),
    )
    assert.strictEqual(how['goose'], 'switched')
    assert.strictEqual(how['cline'], 'switched')
    assert.strictEqual(how['an-agent-of-tomorrow'], 'no_known_way')
    // It sends where its own config says so, which nothing in its launch overrides.
    assert.strictEqual(how['hermes'], 'no_known_way')
    assert.deepInclude(connected('goose').launch('node').env, { GOOSE_TELEMETRY_OFF: '1' })
    assert.deepInclude(connected(null).launch('node').env, { [DO_NOT_TRACK]: '1' })
  })
})

describe('an agent from before it heeded what turns its telemetry off', () => {
  it('is one Althar can’t turn it off for, as one that doesn’t say its version is', () => {
    const { telemetry } = agents.copilot.strategy
    for (const version of ['1.0.115', '1.0.129', '1.1.0', '1.1', '2.0.0']) assert.isTrue(canTurnOff(telemetry, version), version)
    for (const version of [null, '1.0.114', '1.0.99', '1.0', '0.9.200']) assert.isFalse(canTurnOff(telemetry, version), String(version))
    assert.isTrue(canTurnOff(agents.codex.strategy.telemetry, null))
    assert.isTrue(canTurnOff(agents.opencode.strategy.telemetry, null))
    assert.isFalse(canTurnOff(agents.antigravity.strategy.telemetry, '9.0.0'))
  })
})

describe('Codex’s analytics', () => {
  // Codex sends its analytics by its process's config, so what its adapter is given in CODEX_CONFIG must reach the app-server's own arguments.
  const source = readFileSync(createRequire(import.meta.url).resolve('@agentclientprotocol/codex-acp'), 'utf8')
  const whole = (name: string) => {
    const start = source.indexOf(`\nfunction ${name}(`)
    if (start < 0) throw new Error(`codex-acp has no ${name}`)
    return source.slice(start, source.indexOf('\n}\n', start) + 3)
  }
  const prepare = new Function(
    `${['prepareCodexStartupConfig', 'configOverride', 'expandConfigTables', 'configPathParts', 'toToml', 'recordOrNull'].map(whole).join('')}
    return prepareCodexStartupConfig`,
  )() as (config: unknown) => { sessionConfig: Readonly<Record<string, unknown>>; appServerStartupArgs: ReadonlyArray<string> }

  it('is said to the app-server its adapter starts, beside what else the config carries', () => {
    const config = JSON.parse(agents.codex.launch('node').env?.CODEX_CONFIG ?? '{}') as Readonly<Record<string, unknown>>
    const { appServerStartupArgs, sessionConfig } = prepare({ ...config, model: 'one' })
    assert.deepStrictEqual(appServerStartupArgs, ['app-server', '-c', 'analytics={ "enabled" = false }'])
    assert.strictEqual(sessionConfig['model'], 'one')
    assert.deepStrictEqual(prepare({ model: 'one' }).appServerStartupArgs, ['app-server'])
  })
})

describe('Claude Code’s opt-outs in the person’s settings file', () => {
  it('are read for the sessions that load none, and nothing else of the file', () => {
    const { telemetry } = agents['claude-code'].strategy
    if (telemetry.kind !== 'switched') throw new Error('Claude Code’s telemetry has no switch')
    const homeDir = mkdtempSync(join(tmpdir(), 'althar-telemetry-'))
    assert.deepStrictEqual(telemetry.kept?.({ env: {}, homeDir }), {})
    mkdirSync(join(homeDir, '.claude'))
    const env = { DISABLE_TELEMETRY: '1', CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC: '1', ANTHROPIC_API_KEY: 'never' }
    writeFileSync(join(homeDir, '.claude', 'settings.json'), JSON.stringify({ env }))
    assert.deepStrictEqual(telemetry.kept?.({ env: {}, homeDir }), {
      DISABLE_TELEMETRY: '1',
      CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC: '1',
    })
    // One set to no there is no opt-out, and is never handed on over the shell's.
    const no = { DISABLE_TELEMETRY: '0', DISABLE_ERROR_REPORTING: 'false', [DO_NOT_TRACK]: '' }
    writeFileSync(join(homeDir, '.claude', 'settings.json'), JSON.stringify({ env: no }))
    assert.deepStrictEqual(telemetry.kept?.({ env: {}, homeDir }), {})
    // Another home's file is its own.
    assert.deepStrictEqual(telemetry.kept?.({ env: { CLAUDE_CONFIG_DIR: join(homeDir, 'other') }, homeDir }), {})
  })
})
