import { createHash } from 'node:crypto'
import { readFileSync } from 'node:fs'
import { join } from 'node:path'

/*
 * Whether the web engine this version fetches is there to fetch. No package holds CEF: the app brings it down the first time a page
 * opens, from CEF's own CDN, and takes only the archive whose length and SHA-256 are pinned in it (crates/web/src/install.rs). A pin
 * with a digit wrong, or a build the CDN has taken down, would leave every person without pages, so a release asks first:
 *
 *   node scripts/package/webEngine.ts
 *
 * It reads each archive whole, some 800 MB, and keeps none of it.
 */

/** CEF's names for the systems a release has packages for. */
const SHIPPED = ['linux64', 'macosarm64', 'macosx64', 'windows64']

interface Pin {
  readonly platform: string
  readonly size: number
  readonly sha256: string
  readonly url: string
}

/** What the app's own source pins, each with the address it is fetched from. */
export const pinsIn = (source: string): ReadonlyArray<Pin> => {
  const constant = (name: string) => new RegExp(`const ${name}: &str = "([^"]+)"`).exec(source)?.[1]
  const [version, cdn] = [constant('CEF_VERSION'), constant('CDN')]
  if (version === undefined || cdn === undefined) throw new Error('install.rs no longer says CEF_VERSION and CDN as this reads them.')
  return [...source.matchAll(/platform: "(\w+)",\s+size: ([\d_]+),\s+sha256: "([0-9a-f]{64})"/g)].map(
    ([, platform = '', size = '', sha256 = '']) => ({
      platform,
      size: Number(size.replaceAll('_', '')),
      sha256,
      url: `${cdn}/cef_binary_${version.replaceAll('+', '%2B')}_${platform}_minimal.tar.bz2`,
    }),
  )
}

/** What is wrong with the archive a pin names; none where it is the one pinned. */
const wrongWith = async ({ url, size, sha256 }: Pin): Promise<string | undefined> => {
  const answer = await fetch(url)
  if (!answer.ok || answer.body === null) return `${url} answers ${answer.status}`
  const hash = createHash('sha256')
  let length = 0
  for await (const chunk of answer.body) {
    hash.update(chunk)
    length += chunk.byteLength
  }
  if (length !== size) return `${url} is ${length} bytes, and the app pins ${size}`
  const found = hash.digest('hex')
  return found === sha256 ? undefined : `${url} has the SHA-256 ${found}, and the app pins ${sha256}`
}

if (import.meta.main) {
  const pins = pinsIn(readFileSync(join(import.meta.dirname, '../../crates/web/src/install.rs'), 'utf8'))
  const wrong: Array<string> = []
  for (const platform of SHIPPED) {
    const pin = pins.find((one) => one.platform === platform)
    const why = pin === undefined ? `The app pins no web engine for ${platform}` : await wrongWith(pin)
    if (why !== undefined) wrong.push(why)
    else process.stdout.write(`${platform}: the CDN has the archive the app pins\n`)
  }
  if (wrong.length > 0) throw new Error(`The web engine this version fetches isn't there:\n${wrong.join('\n')}`)
}
