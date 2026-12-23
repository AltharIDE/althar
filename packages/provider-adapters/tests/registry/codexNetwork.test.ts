import { readFileSync } from 'node:fs'
import { createRequire } from 'node:module'

import { describe, expect, it } from 'vitest'

// Run the installed adapter's own modes and its methods that set their permissions, against a recording app-server.
// This catches an upstream turn or thread setting overriding the session's CODEX_CONFIG or Althar's approval policy.
const source = readFileSync(createRequire(import.meta.url).resolve('@agentclientprotocol/codex-acp'), 'utf8')
const between = (from: string, to: string) => {
  const start = source.indexOf(from)
  const end = source.indexOf(to, start)
  if (start < 0 || end < 0) throw new Error(`codex-acp has no ${from.trim()}`)
  return source.slice(start, end)
}
const whole = (name: string) => `${between(`\nfunction ${name}(`, '\n}\n')}\n}\n`

interface Mode {
  readonly sandboxPolicy: Readonly<Record<string, unknown>>
}
type Method = (this: unknown, ...args: unknown[]) => Promise<unknown>
const adapter = new Function(
  'buildPromptItems',
  `${between('var AgentMode = class', '\n// src/')}
  ${whole('sessionPermissionSettings')}
  ${whole('altharPermissionSettings')}
  return {
    modes: { workspaceWrite: AgentMode.WorkspaceWrite, readOnly: AgentMode.ReadOnly },
    ${between('  async sendPrompt(', '  async runPromptTurn(')},
    ${between('  async setPermissionMode(', '  async setCollaborationMode(')}
  }`,
)(() => []) as { modes: Record<'workspaceWrite' | 'readOnly', Mode>; sendPrompt: Method; setPermissionMode: Method }

const types = ['workspaceWrite', 'readOnly'] as const
const session = { sessionId: 'probe', cwd: '/work', additionalDirectories: [] }

/** What a turn in the mode sends, and what setting the mode saves on the thread, which the turns Codex starts itself take. */
const sent = async (mode: Mode, network: boolean) => {
  const settings: Array<Record<string, unknown>> = []
  const keep = (params: Record<string, unknown>) => {
    settings.push(params)
    return Promise.resolve()
  }
  const client = {
    config: { 'sandbox_workspace_write.network_access': network },
    refreshSkills: () => Promise.resolve(),
    runPromptTurn: keep,
    codexClient: { threadSettingsUpdate: keep },
  }
  await adapter.sendPrompt.call(client, { sessionId: 'probe', prompt: [] }, mode, { model: 'test', effort: 'low' }, null, false, session)
  await adapter.setPermissionMode.call(client, session, mode)
  return settings
}

describe('Codex’s sandbox on every turn', () => {
  for (const type of types)
    for (const network of [true, false])
      it(`${type} respects network_access=${network} without changing approval policy`, async () => {
        const mode = adapter.modes[type]
        const all = await sent(mode, network)
        expect(all).toHaveLength(2)
        for (const settings of all) {
          expect(settings.sandboxPolicy).toEqual({ ...mode.sandboxPolicy, networkAccess: network })
          expect(settings.approvalPolicy).toBe('on-request')
          expect(settings.approvalsReviewer).toBe('user')
        }
        expect(mode.sandboxPolicy.networkAccess).toBe(false)
      })

  // Codex reads only its own safe list without asking: anything else, an irreversible host command included, reaches Althar.
  it('takes Althar’s approval policy for the turn and the thread when it sets one', async () => {
    process.env.ALTHAR_APPROVAL_POLICY = 'untrusted'
    try {
      const mode = adapter.modes.workspaceWrite
      for (const settings of await sent(mode, true)) {
        expect(settings.approvalPolicy).toBe('untrusted')
        expect(settings.sandboxPolicy).toEqual({ ...mode.sandboxPolicy, networkAccess: true })
      }
    } finally {
      delete process.env.ALTHAR_APPROVAL_POLICY
    }
  })

  // A role that only reads is held by its sandbox, not asked about every read: on 9 Dec a reviewer asked 24 times in 45 s.
  it('holds a read-only turn in its sandbox, offline, asking only beyond it, where Althar says so', async () => {
    process.env.ALTHAR_APPROVAL_POLICY = 'untrusted'
    process.env.ALTHAR_READ_ONLY_SANDBOXED = '1'
    try {
      for (const reading of await sent(adapter.modes.readOnly, true))
        expect([reading.approvalPolicy, reading.sandboxPolicy]).toEqual(['on-request', adapter.modes.readOnly.sandboxPolicy])
      // A lead's turn is as it was: every command Codex doesn't read as safe reaches Althar, on the network.
      for (const leading of await sent(adapter.modes.workspaceWrite, true))
        expect([leading.approvalPolicy, (leading.sandboxPolicy as { networkAccess?: boolean } | undefined)?.networkAccess]).toEqual([
          'untrusted',
          true,
        ])
    } finally {
      delete process.env.ALTHAR_APPROVAL_POLICY
      delete process.env.ALTHAR_READ_ONLY_SANDBOXED
    }
  })
})
