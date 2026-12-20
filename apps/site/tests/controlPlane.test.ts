import { readFileSync } from 'node:fs'

import { describe, expect, it, vi } from 'vite-plus/test'

import { CONTROL_PLANE_PATHS, isControlPlanePath, toControlPlane } from '../worker/controlPlane'
import worker from '../worker/index'

/*
 * Althar Cloud's sign-in pages and API at althar.ai: the Worker passes their
 * paths on to the cloud's control plane, as they came, and gives back its
 * answer.
 */

const ORIGIN = 'https://cloud.althar.ai'

describe("the cloud's sign-in pages on the site", () => {
  it('takes the control plane’s paths and what is under them, and nothing beside them', () => {
    for (const path of [
      '/device',
      '/device/done',
      '/server',
      '/sign-in',
      '/sign-in/help/ask',
      '/auth/github/callback',
      '/welcome/picture',
      '/passkeys/new',
      '/fonts/inter.woff2',
      '/api/avatars/9f2c',
      '/api',
      '/api/token',
      '/api/me/sessions',
      '/api/relay/trust',
    ])
      expect(isControlPlanePath(path), path).toBe(true)
    for (const path of ['/', '/devices', '/sign-inside', '/servers', '/docs', '/apis', '/api-docs', '/pair', '/seal/ring.svg'])
      expect(isControlPlanePath(path), path).toBe(false)
  })

  it('has the Worker asked first for each of them', () => {
    const config = readFileSync(new URL('../wrangler.jsonc', import.meta.url), 'utf8')
    for (const path of CONTROL_PLANE_PATHS) expect(config, path).toContain(`"${path}"`)
  })

  it('passes a request on as it came, with the address Cloudflare saw rather than one the browser wrote', async () => {
    const send = vi.fn<(request: Request) => Promise<Response>>(async () => new Response(null))
    await toControlPlane(
      new Request('https://althar.ai/sign-in?next=%2Fdevice', {
        method: 'POST',
        headers: {
          cookie: '__Host-session=abc',
          'content-type': 'application/x-www-form-urlencoded',
          'cf-connecting-ip': '203.0.113.7',
          'x-forwarded-for': '192.0.2.9',
        },
        body: 'email=someone%40example.com',
      }),
      ORIGIN,
      send as unknown as typeof fetch,
    )
    const sent = send.mock.calls[0]![0]
    expect(sent.url).toBe('https://cloud.althar.ai/sign-in?next=%2Fdevice')
    expect(sent.method).toBe('POST')
    expect(sent.redirect).toBe('manual')
    expect(await sent.text()).toBe('email=someone%40example.com')
    expect(sent.headers.get('cookie')).toBe('__Host-session=abc')
    expect(sent.headers.get('content-type')).toBe('application/x-www-form-urlencoded')
    expect(sent.headers.get('x-forwarded-for')).toBe('203.0.113.7')
    expect(sent.headers.get('x-forwarded-host')).toBe('althar.ai')
    expect(sent.headers.get('x-forwarded-proto')).toBe('https')
  })

  it('gives back the control plane’s redirect and cookie as it gave them', async () => {
    const answer = new Response(null, {
      status: 302,
      headers: { location: 'https://althar.ai/device/done', 'set-cookie': '__Host-session=def; Path=/; Secure; HttpOnly' },
    })
    const given = await toControlPlane(new Request('https://althar.ai/device'), ORIGIN, (async () => answer) as unknown as typeof fetch)
    expect(given.status).toBe(302)
    expect(given.headers.get('location')).toBe('https://althar.ai/device/done')
    expect(given.headers.get('set-cookie')).toBe('__Host-session=def; Path=/; Secure; HttpOnly')
  })

  it('leaves the paths to the static site until it knows where the control plane is', async () => {
    const assets = { fetch: vi.fn(async () => new Response('the page that isn’t there', { status: 404 })) }
    const send = vi.fn(async () => new Response('the device page'))
    vi.stubGlobal('fetch', send)
    try {
      expect((await worker.fetch(new Request('https://althar.ai/device'), { ASSETS: assets })).status).toBe(404)
      expect(send).not.toHaveBeenCalled()
      expect(await (await worker.fetch(new Request('https://althar.ai/device'), { ASSETS: assets, CONTROL_PLANE: ORIGIN })).text()).toBe(
        'the device page',
      )
      expect((await worker.fetch(new Request('https://althar.ai/docs'), { ASSETS: assets, CONTROL_PLANE: ORIGIN })).status).toBe(404)
    } finally {
      vi.unstubAllGlobals()
    }
  })
})
