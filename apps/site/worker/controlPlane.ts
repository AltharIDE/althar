/*
 * Althar Cloud at althar.ai: althar.ai/device, /server, /sign-in and the
 * rest of its sign-in pages are drawn by the cloud's control plane, which runs
 * at a name of its own under althar.ai, and its API, which the desktop and the
 * phone call at althar.ai/api, is its too. Their paths are passed on to it as
 * they came, and its answer comes back as it gave it, its redirects and
 * cookies too, so to the browser they are althar.ai's.
 *
 * CONTROL_PLANE is where it is (wrangler.jsonc's vars). Without it the paths
 * are the static site's, which has nothing at them.
 */

/** The control plane's paths: each of them, and what is under it. */
const PATHS = ['/sign-in', '/auth', '/welcome', '/device', '/server', '/confirm', '/passkeys', '/sign-out', '/fonts', '/api']

/** The same paths, as wrangler.jsonc's `run_worker_first` names them. */
export const CONTROL_PLANE_PATHS = PATHS.flatMap((path) => [path, `${path}/*`])

export function isControlPlanePath(pathname: string): boolean {
  return PATHS.some((path) => pathname === path || pathname.startsWith(`${path}/`))
}

/**
 * The request, sent on to the control plane at `origin`. It counts sign-ins
 * by the address that asked, so that goes on as `X-Forwarded-For`, the one
 * Cloudflare saw, in place of any the browser sent.
 */
export function toControlPlane(request: Request, origin: string, send: typeof fetch = fetch): Promise<Response> {
  const asked = new URL(request.url)
  const headers = new Headers(request.headers)
  headers.delete('host')
  headers.delete('x-forwarded-for')
  const from = request.headers.get('cf-connecting-ip')
  if (from !== null) headers.set('x-forwarded-for', from)
  headers.set('x-forwarded-host', asked.host)
  headers.set('x-forwarded-proto', asked.protocol.slice(0, -1))
  const body = request.method === 'GET' || request.method === 'HEAD' ? null : request.body
  return send(
    new Request(new URL(asked.pathname + asked.search, origin), {
      method: request.method,
      headers,
      body,
      // Its redirects are the browser's to follow, at althar.ai.
      redirect: 'manual',
      ...(body === null ? {} : { duplex: 'half' }),
    } as RequestInit),
  )
}
