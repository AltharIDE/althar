import { existsSync, mkdirSync, mkdtempSync, readFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { apiClient, authenticateApiClient, openApiSocket, openLocalConnection, readLocalEndpoint } from '@althar/transport-node'
import { expect, type Page, test } from '@playwright/test'
import { Effect } from 'effect'

import { repository } from '../tests/repository'
import { launch, openFirstProject, still } from './support'

/*
 * The command line reaches the desktop's workspace while Althar is open, as nothing has to be set for it (ADR-048): on a
 * fresh profile its private socket listens from the start, a client on it lists the projects as `althar inspect
 * --profile` does, and one without this launch's secret is refused, as is a call only the person may make, and one
 * only their own clients may, as letting a phone in. Turned off in Settings › Work on this computer, the socket shuts
 * and its descriptor goes, and the command line says how to let it in again; the choice holds after a restart, and
 * turned on again it listens afresh. The shots of the switch are kept in test-results/commandLine.
 */

const SWITCH = 'Let the command line reach Althar'

/** Settings › Work on this computer, in the Settings tab, once the window has its tabs and so hears the shortcut. */
const thisComputer = async (page: Page) => {
  await expect(page.getByRole('navigation', { name: 'Projects' })).toBeVisible()
  await page.keyboard.press('ControlOrMeta+Shift+Comma')
  await page
    .getByRole('navigation', { name: 'Settings' })
    .getByRole('button', { name: /^Work on/ })
    .click()
  return page.getByRole('main').getByRole('switch', { name: SWITCH })
}

/** The switch's row, for its shot: the innermost block that holds both its name and the switch. */
const rowOf = (page: Page) =>
  page
    .getByRole('main')
    .locator('div')
    .filter({ has: page.getByRole('switch', { name: SWITCH }) })
    .filter({ hasText: SWITCH })
    .last()

/** What a client on the socket reads of the workspace, as `althar inspect --profile` does: its projects, by name. */
const projectsOver = (profile: string) =>
  Effect.runPromise(
    Effect.scoped(
      Effect.gen(function* () {
        const { api } = yield* apiClient(yield* openLocalConnection(profile))
        return (yield* api.ListProjects()).projects.map((project) => project.name)
      }),
    ),
  )

test('the command line reaches Althar from the start, until the person turns it off, and that holds after a restart', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const profile = join(home, 'profile')
  const descriptor = join(profile, 'api', 'endpoint.json')
  mkdirSync('test-results/commandLine', { recursive: true })
  let { electronApp, page } = await launch(home)
  try {
    await openFirstProject(electronApp, page, repository(home))

    // Nothing set: the socket listens, and a client on it lists the project.
    await expect.poll(() => existsSync(descriptor)).toBe(true)
    expect(await projectsOver(profile)).toEqual(['kestrel'])
    const endpoint = await Effect.runPromise(readLocalEndpoint(profile))
    // A client without this launch's secret isn't let in.
    const stranger = await Effect.runPromise(
      Effect.scoped(
        Effect.flip(
          Effect.flatMap(openApiSocket(endpoint.address), (port) =>
            authenticateApiClient(port, endpoint.workspaceId, { kind: 'secret', secret: '0'.repeat(64) }),
          ),
        ),
      ),
    )
    expect(['AuthenticationFailed', 'ConnectionClosed']).toContain(stranger.reason)
    // One let in can't speak for the person: letting reviews post themselves is theirs alone.
    const posting = await Effect.runPromise(
      Effect.scoped(
        Effect.gen(function* () {
          const { api } = yield* apiClient(yield* openLocalConnection(profile))
          return yield* Effect.flip(api.SetPostTeamReviews({ commandId: `cmd_${'7'.repeat(32)}`, on: true }))
        }),
      ),
    )
    expect(posting.reason).toBe('PersonRequired')
    // Nor let a device in: turning on phone access and making a pairing code stay with the person, in the window.
    const letting = await Effect.runPromise(
      Effect.scoped(
        Effect.gen(function* () {
          const { api, info } = yield* apiClient(yield* openLocalConnection(profile))
          expect(info.calls ?? []).not.toContain('CreatePairingCode')
          return [
            yield* Effect.flip(api.SetPhoneAccess({ commandId: `cmd_${'8'.repeat(32)}`, on: true })),
            yield* Effect.flip(api.CreatePairingCode({})),
          ]
        }),
      ),
    )
    expect(letting.map((refused) => refused.reason)).toEqual(['Forbidden', 'Forbidden'])

    // On in Settings, with what else reaches it, light and dark.
    const line = await thisComputer(page)
    await expect(line).toHaveAttribute('aria-checked', 'true')
    for (const scheme of ['light', 'dark'] as const) {
      await page.emulateMedia({ colorScheme: scheme })
      await line.scrollIntoViewIfNeeded()
      await still(page)
      await rowOf(page).screenshot({ path: `test-results/commandLine/on-${scheme}.png`, scale: 'css' })
    }
    await page.emulateMedia({ colorScheme: 'light' })

    // Turned off, the socket shuts, its descriptor goes, and the command line says how to let it in again.
    await line.click()
    await expect(line).toHaveAttribute('aria-checked', 'false')
    await expect.poll(() => existsSync(descriptor)).toBe(false)
    const shut = await Effect.runPromise(Effect.flip(Effect.scoped(openLocalConnection(profile))))
    expect(shut.why).toBe('not_listening')
    expect(shut.message).toContain('turn on Let the command line reach Althar in Settings › Work on this')
    await still(page)
    await rowOf(page).screenshot({ path: 'test-results/commandLine/off-light.png', scale: 'css' })
    expect(JSON.parse(readFileSync(join(profile, 'desktop.json'), 'utf8'))).toMatchObject({ commandLine: false })

    // After a restart it stays off: Settings reads it so, and as main has read it so, the runtime never opened the socket.
    await electronApp.close()
    ;({ electronApp, page } = await launch(home))
    const again = await thisComputer(page)
    await expect(again).toHaveAttribute('aria-checked', 'false')
    expect(existsSync(descriptor)).toBe(false)

    // Turned on again, it listens afresh, with a secret of its own.
    await again.click()
    await expect.poll(() => existsSync(descriptor)).toBe(true)
    expect((await Effect.runPromise(readLocalEndpoint(profile))).secret).not.toBe(endpoint.secret)
    expect(await projectsOver(profile)).toEqual(['kestrel'])
  } finally {
    await electronApp.close()
  }
})
