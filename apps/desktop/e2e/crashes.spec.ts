import { mkdirSync, mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { expect, launch } from './driver/driver'
import { pastTheTour } from './driver/flows'
import { posthog } from './fakePosthog'

/*
 * An error Althar handles is reported (ADR-046), to a PostHog on this computer (fakePosthog.ts). The crashes themselves,
 * masked, and their switch are crashReports.spec.ts's.
 */

// Its stand-in's failure is the TypeScript runtime's own: in Rust a status command that isn't there reads as unknown, and nothing fails
// to be reported (apps/runtime/specs.json). A check that does fail is held there by crates/runtime/tests/agent_checks.rs.
test.skip(process.env.ALTHAR_RUNTIME_PROGRAM !== undefined, 'the runtime in Rust takes a status command that isn’t there as unknown')

test('keeps an agent it couldn’t check to that agent, shows the others as they are, and reports it as handled', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  mkdirSync(join(home, 'Projects'))
  const fake = await posthog()
  // Codex's status command isn't there: its check fails, and nothing else's does.
  const app = await launch(home, { ALTHAR_FAKE_POSTHOG: fake.url, ALTHAR_FAKE_UNCHECKED: 'codex' })
  const page = app.window
  try {
    await pastTheTour(page)
    const agents = page.getByRole('list', { name: /^Agents on / })
    await expect(agents.getByText('Claude Code')).toBeVisible()
    await expect(agents.getByText('Codex')).toBeVisible()
    await expect(page.getByText("Althar's runtime couldn't do that. Its log has the details.")).toHaveCount(0)
    await expect
      .poll(() =>
        fake.events
          .filter((event) => event.event === '$exception')
          .map((event) => {
            const [exception] = event.properties.$exception_list ?? []
            return `${event.properties.where} ${event.properties.agent} ${exception?.type}: ${exception?.value}`
          }),
      )
      .toContain('Status.account codex Error: Codex’s status command isn’t there')
    const handled = fake.events.find((event) => event.properties.where === 'Status.account')
    expect(handled?.properties).toMatchObject({ process: 'runtime', $exception_level: 'error' })
    expect(JSON.stringify(handled)).toContain('"handled":true')
  } finally {
    await app.close()
    await fake.close()
  }
})
