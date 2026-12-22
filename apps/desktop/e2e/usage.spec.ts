import { mkdirSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs'
import { createServer } from 'node:http'
import type { AddressInfo } from 'node:net'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { gunzipSync } from 'node:zlib'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { expect, launch } from './driver/driver'
import { openMadeProject, startTask, toFirstProject } from './driver/flows'

/*
 * Anonymous usage data (ADR-036), from the app as someone uses it: what the
 * runtime says happened reaches PostHog from the main process, named events
 * only, while the switch is on; once it is off, nothing leaves. PostHog here
 * is a server on this computer (ALTHAR_FAKE_POSTHOG), which keeps every
 * request it is sent.
 */

interface Sent {
  readonly event: string
  readonly distinct_id: string
  readonly properties: Readonly<Record<string, unknown>>
}

/** PostHog, as far as Althar can tell: every request it is sent, and the events in them. */
const posthog = async () => {
  const requests: Array<string> = []
  const events: Array<Sent> = []
  const server = createServer((request, response) => {
    const chunks: Array<Buffer> = []
    request.on('data', (chunk: Buffer) => chunks.push(chunk))
    request.on('end', () => {
      const body = Buffer.concat(chunks)
      const text = body[0] === 0x1f && body[1] === 0x8b ? gunzipSync(body).toString() : body.toString()
      requests.push(`${request.method} ${request.url}`)
      try {
        const read = JSON.parse(text) as { batch?: ReadonlyArray<Sent> } & Sent
        events.push(...(read.batch ?? [read]))
      } catch {
        // Not an event: kept as a request all the same.
      }
      response.writeHead(200, { 'content-type': 'application/json' }).end('{"status":1}')
    })
  })
  await new Promise<void>((resolve) => server.listen(0, '127.0.0.1', resolve))
  const { port } = server.address() as AddressInfo
  return { url: `http://127.0.0.1:${port}`, requests, events, close: () => new Promise((resolve) => server.close(resolve)) }
}

test('sends usage data while its switch is on, named events only, and nothing once it is off', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const projects = join(home, 'Projects')
  mkdirSync(projects)
  const repo = repository(projects)
  const fake = await posthog()
  const app = await launch(home, { ALTHAR_FAKE_POSTHOG: fake.url })
  const { window } = app
  const names = () => fake.events.map((event) => event.event)
  try {
    // Althar opened, sent at once: on by default, and the first screen doesn't ask.
    await expect.poll(names).toContain('app_opened')
    await expect.poll(names).toContain('app_window_opened')
    expect(fake.events.find((event) => event.event === 'app_opened')?.properties).toMatchObject({ launch: 'foreground', install: 'new' })
    await expect(window.getByRole('switch', { name: 'Usage data' })).toHaveCount(0)

    // The first project, of the repository found, and a task started on it.
    await toFirstProject(window)
    await window
      .getByRole('list', { name: 'Repositories for the project' })
      .getByRole('checkbox', { name: /kestrel/ })
      .click()
    await window.getByRole('button', { name: /Make the project/ }).click()
    await expect.poll(names).toContain('onboarding_project_attempt')
    expect(names()).not.toContain('onboarding_completed')
    await openMadeProject(window)
    await expect(window.getByRole('heading', { name: 'kestrel', level: 1 })).toBeVisible()
    await expect.poll(names).toEqual(expect.arrayContaining(['project_made', 'first_screen_done', 'onboarding_completed']))
    expect(fake.events.find((event) => event.event === 'onboarding_project_attempt')?.properties).toMatchObject({
      source: 'folder',
      outcome: 'created',
    })
    expect(fake.events.filter((event) => event.event === 'onboarding_step_seen').map((event) => event.properties.step)).toEqual(
      expect.arrayContaining(['agents', 'project', 'code']),
    )
    await startTask(window, 'Add a retry to the checkout call')
    await expect.poll(names).toContain('task_started')

    // Each as this install, anonymous, with the app's version and system; nothing names the project, its folder, the task or
    // what was said.
    const [first] = fake.events
    expect(new Set(fake.events.map((event) => event.distinct_id)).size).toBe(1)
    expect(first?.properties).toMatchObject({ $process_person_profile: false, $geoip_disable: true })
    expect(first?.properties.$app_version).toEqual(expect.any(String))
    const sent = JSON.stringify(fake.events)
    for (const named of ['kestrel', 'retry', 'checkout', home, repo]) expect(sent.toLowerCase()).not.toContain(named.toLowerCase())
    expect(fake.events.find((event) => event.event === 'project_made')?.properties).toMatchObject({ repositories: 1 })
    // What went, to read.
    mkdirSync('test-results', { recursive: true })
    writeFileSync('test-results/usage-events.json', `${JSON.stringify(fake.events, null, 2)}\n`)

    // Off in Settings, under About Althar: nothing more leaves, whatever happens. ⌘⇧, goes there once the bar is there.
    await expect(window.getByRole('button', { name: /^Althar settings/ })).toBeVisible()
    await window.keyboard.press('ControlOrMeta+Shift+Comma')
    await window.getByRole('navigation', { name: 'Settings' }).getByRole('button', { name: 'About Althar' }).click()
    const usage = window.getByRole('main').getByRole('switch', { name: 'Usage data' })
    await usage.click()
    await expect(usage).toHaveAttribute('aria-checked', 'false')
    const saved = () =>
      (JSON.parse(readFileSync(join(home, 'profile', 'desktop.json'), 'utf8')) as { readonly usageData?: boolean }).usageData
    await expect.poll(saved).toBe(false)
    await window.screenshot({ path: 'test-results/settings-usage-data.png', animations: 'disabled' })
    await window.getByRole('navigation', { name: 'Projects' }).getByRole('button', { name: 'Close Settings' }).click()
    const before = fake.requests.length
    await window
      .getByRole('navigation', { name: 'Projects' })
      .getByRole('button', { name: /^kestrel/ })
      .click()
    const off = fake.events.length
    await startTask(window, 'Name the limits better')
    await expect(window.getByRole('article', { name: 'Name the limits better' }).getByText('Ready', { exact: true }).first()).toBeVisible()
    await expect(window.getByRole('button', { name: /Open task/ })).toHaveCount(2)
    expect(fake.requests.slice(before)).toEqual([])

    // On again, the next task started is sent: the one started while it was off would have gone before it, and never does.
    await window.keyboard.press('ControlOrMeta+Shift+Comma')
    await window.getByRole('navigation', { name: 'Settings' }).getByRole('button', { name: 'About Althar' }).click()
    await usage.click()
    await expect(usage).toHaveAttribute('aria-checked', 'true')
    await expect.poll(saved).toBe(true)
    await window.getByRole('navigation', { name: 'Projects' }).getByRole('button', { name: 'Close Settings' }).click()
    await window
      .getByRole('navigation', { name: 'Projects' })
      .getByRole('button', { name: /^kestrel/ })
      .click()
    await startTask(window, 'Log the refunds')
    const started = () => fake.events.slice(off).filter((event) => event.event === 'task_started')
    await expect.poll(started).toHaveLength(1)
  } finally {
    await app.close()
    await fake.close()
  }
})
