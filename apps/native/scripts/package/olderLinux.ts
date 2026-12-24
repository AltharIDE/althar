import { execFileSync, spawnSync } from 'node:child_process'
import { mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync } from 'node:fs'
import { join } from 'node:path'

import { OLDEST_GLIBC } from './needs.ts'

/*
 * The AppImage opened on Linuxes older than the runner that made it (`bun run older-linux`, after `bun run package`), each in a
 * container with no more than Althar asks for: a C library as old as its feed promises (needs.ts), and a Mesa whose software
 * Vulkan opens a window and shows nothing in it. Neither has a desktop, a session bus, a keyring, sound or a compositor.
 *
 * It passes only once the first screen can be seen: a program too new for the computer doesn't start, and one that starts can
 * still leave its window black. So what is on the display is read as well as what Althar says: Xvfb keeps its screen in a
 * file, as an XWD picture. Pictures and logs are left in out/older-linux.
 *
 * On one older than its feed promises, where the loader refuses it, the AppImage says so in words (beforeAppImage.ts).
 *
 * `--app=<path>` tries another AppImage.
 */

const LINUXES = {
  'almalinux:9': `RUN dnf install -y -q libxcb fontconfig libxkbcommon libxkbcommon-x11 mesa-dri-drivers mesa-vulkan-drivers \\
  mesa-libGL mesa-libEGL dejavu-sans-fonts util-linux xorg-x11-server-Xvfb`,
  'ubuntu:22.04': `RUN apt-get update -qq && apt-get install -y -qq --no-install-recommends libxcb1 libfontconfig1 libxkbcommon0 \\
  libxkbcommon-x11-0 mesa-vulkan-drivers libgl1-mesa-dri libegl1 libgl1 fonts-dejavu-core xvfb`,
}
const TOO_OLD = 'debian:11'
/** Fewer colours than any screen of Althar's, whose letters alone are drawn in more; a black window is one or two. */
const FEWEST = 100

const out = join(import.meta.dirname, '..', '..', 'out')
const kept = join(out, 'older-linux')
const dist = join(out, 'dist')
const given = process.argv.find((arg) => arg.startsWith('--app='))?.slice('--app='.length)
const app = given ?? join(dist, readdirSync(dist).find((name) => name.endsWith('.AppImage')) ?? 'Althar.AppImage')

const docker = (...args: ReadonlyArray<string>) => spawnSync('docker', args, { encoding: 'utf8', maxBuffer: 1 << 28 })
const sleep = (ms: number) => new Promise((done) => setTimeout(done, ms))

/** How many colours an XWD picture of 32 bits a pixel has. */
const coloursIn = (picture: Buffer): number => {
  const said = (at: number) => picture.readUInt32BE(at * 4)
  const [header, width, height, perPixel, perLine, table] = [said(0), said(4), said(5), said(11), said(12), said(19)]
  if (perPixel !== 32) throw new Error(`The display is kept in ${perPixel} bits a pixel, and this reads 32.`)
  const colours = new Set<number>()
  for (let row = 0; row < height; row += 1)
    for (let column = 0; column < width; column += 1)
      colours.add(picture.readUInt32LE(header + table * 12 + row * perLine + column * 4) & 0xffffff)
  return colours.size
}

const image = (linux: keyof typeof LINUXES) => {
  const name = `althar-on-${linux.replace(':', '-')}`
  const proxies = ['HTTP_PROXY', 'HTTPS_PROXY'].filter((one) => process.env[one] !== undefined).flatMap((one) => ['--build-arg', one])
  const file = `FROM ${linux}\n${LINUXES[linux]}\nRUN useradd -m person\nUSER person\nWORKDIR /home/person\n`
  execFileSync('docker', ['build', '--quiet', '--network', 'host', ...proxies, '-t', name, '-'], {
    input: file,
    stdio: ['pipe', 'ignore', 'inherit'],
  })
  return name
}

/** What went wrong on it, or nothing. */
const opens = async (linux: keyof typeof LINUXES): Promise<string | undefined> => {
  const name = image(linux)
  const folder = mkdtempSync(join(kept, `${name}-`))
  const run = [
    'mkdir screen',
    'Xvfb :9 -screen 0 1280x800x24 -noreset -fbdir screen > xvfb.log 2>&1 &',
    'until [ -e /tmp/.X11-unix/X9 ]; do sleep 0.1; done',
    '/Althar.AppImage > said.log 2>&1',
    'echo "ended with $?" > ended',
    // Its logs are read after it.
    'sleep 600',
  ].join('\n')
  const env = {
    DISPLAY: ':9',
    ALTHAR_PROFILE: '/home/person/profile',
    ALTHAR_UPDATE_FEED: 'http://127.0.0.1:47999/',
    DO_NOT_TRACK: '1',
    // A container has no FUSE.
    APPIMAGE_EXTRACT_AND_RUN: '1',
  }
  const started = docker(
    'run',
    '--detach',
    '--rm',
    '--init',
    '--network',
    'none',
    '--volume',
    `${app}:/Althar.AppImage:ro`,
    ...Object.entries(env).flatMap(([key, value]) => ['--env', `${key}=${value}`]),
    name,
    'bash',
    '-c',
    run,
  )
  if (started.status !== 0) return started.stderr
  const container = started.stdout.trim()
  const read = (path: string) => docker('exec', container, 'cat', path).stdout
  const picture = join(folder, 'screen.xwd')
  let [drawn, colours] = [false, 0]
  try {
    for (let second = 0; second < 120; second += 1) {
      await sleep(1000)
      const ended = read('ended')
      if (ended !== '') return `it ${ended.trim()}: ${read('said.log').slice(-2000)}`
      drawn ||= read('profile/logs/main.log').includes('first-screen-drawn')
      if (!drawn) continue
      docker('cp', `${container}:/home/person/screen/Xvfb_screen0`, picture)
      colours = coloursIn(readFileSync(picture))
      if (colours >= FEWEST) {
        process.stdout.write(`PASS: Althar opens on ${linux}, its first screen in ${colours} colours\n`)
        return undefined
      }
    }
    return drawn
      ? `Althar says its first screen is drawn, and the display has ${colours} colours: its window is black`
      : `no first screen in two minutes: ${read('said.log').slice(-2000)}${read('profile/logs/main.log').slice(-4000)}`
  } finally {
    docker('cp', `${container}:/home/person/profile/logs`, folder)
    docker('stop', '--time', '1', container)
  }
}

rmSync(kept, { recursive: true, force: true })
mkdirSync(kept, { recursive: true })
let failed = false
for (const linux of Object.keys(LINUXES) as Array<keyof typeof LINUXES>) {
  const wrong = await opens(linux)
  if (wrong === undefined) continue
  failed = true
  process.stdout.write(`FAIL: Althar doesn't open on ${linux}: ${wrong}\n`)
}
// As nobody in particular, with no display: it never comes to that.
const refused = docker(
  'run',
  '--rm',
  '--network',
  'none',
  '--env',
  'APPIMAGE_EXTRACT_AND_RUN=1',
  '--volume',
  `${app}:/Althar.AppImage:ro`,
  TOO_OLD,
  '/Althar.AppImage',
)
if (refused.status !== 0 && refused.stderr.includes(`it needs glibc ${OLDEST_GLIBC} or later`))
  process.stdout.write(`PASS: on ${TOO_OLD} it says what it needs\n`)
else {
  failed = true
  process.stdout.write(
    `FAIL: on ${TOO_OLD}, too old for it, it ended with ${refused.status}: ${refused.stdout.slice(-1000)}${refused.stderr.slice(-1000)}\n`,
  )
}
process.exit(failed ? 1 : 0)
