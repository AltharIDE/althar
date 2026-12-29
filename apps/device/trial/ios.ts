/*
 * The iOS trial (DEV-164): whether baguette holds up as what draws and drives a task's simulator. It builds a small
 * app, gives a made-up task a simulator, and measures what a person and a lead would feel, then what a second one costs. It needs a Mac
 * with Xcode, `baguette` and Node 24:
 *
 *   node apps/device/trial/ios.ts [folder for the results]
 */
import { execFile, spawn } from 'node:child_process'
import { mkdirSync, writeFileSync } from 'node:fs'
import { request } from 'node:http'
import { cpus, loadavg, totalmem } from 'node:os'
import { join } from 'node:path'
import { createInterface } from 'node:readline'
import { setTimeout as sleep } from 'node:timers/promises'
import { promisify } from 'node:util'

const out = process.argv[2] ?? 'trial-results'
const here = import.meta.dirname
const PORT = 8421
const APP = 'dev.althar.trial'
mkdirSync(out, { recursive: true })

const run = async (program: string, ...args: string[]) =>
  (await promisify(execFile)(program, args, { maxBuffer: 64 << 20, timeout: 300_000 })).stdout.trim()

const timed = async <A>(what: () => Promise<A>) => {
  const from = performance.now()
  const value = await what()
  return { ms: Math.round(performance.now() - from), value }
}

const results: Record<string, unknown> = {}
const failures: string[] = []
const say = (name: string, value: unknown) => {
  results[name] = value
  console.log(`${name}: ${JSON.stringify(value)}`)
}
/** A part of the trial that may fail without ending the rest: what failed is a result too. */
const part = async (name: string, what: () => Promise<unknown>) => {
  try {
    say(name, await what())
  } catch (error) {
    failures.push(name)
    say(name, { failed: String(error).slice(0, 1_500) })
  }
}
const at = (sorted: readonly number[], share: number) =>
  sorted.length === 0 ? null : Math.round(sorted[Math.min(sorted.length - 1, Math.floor(sorted.length * share))]! * 10) / 10

/** Every process a simulator runs, and what they hold: resident, which counts what they share more than once, and footprint, which doesn't. */
const memoryOf = async (udid: string) => {
  const rows = (await run('ps', '-axo', 'pid=,ppid=,rss=,command='))
    .split('\n')
    .map((line) => line.trim().match(/^(\d+)\s+(\d+)\s+(\d+)\s+(.*)$/))
    .filter((row) => row !== null)
    .map((row) => ({ pid: row[1]!, parent: row[2]!, rss: Number(row[3]), command: row[4]! }))
  const mine = new Set(rows.filter((row) => row.command.includes('launchd_sim') && row.command.includes(udid)).map((row) => row.pid))
  for (let grew = true; grew; ) {
    grew = false
    for (const row of rows)
      if (!mine.has(row.pid) && mine.has(row.parent)) {
        mine.add(row.pid)
        grew = true
      }
  }
  const rss = rows.filter((row) => mine.has(row.pid)).reduce((sum, row) => sum + row.rss, 0)
  const footprint = await run('sudo', '-n', 'footprint', ...[...mine].flatMap((pid) => ['-p', pid])).then(
    (said) => said.match(/(?:Total|Summary)[^\n]*?([\d.]+ [KMG]B)/i)?.[1] ?? said.slice(-300),
    () => 'not read',
  )
  return { processes: mine.size, rssMiB: Math.round(rss / 1024), footprint }
}
const freePercent = async () => Number((await run('memory_pressure', '-Q')).match(/free percentage: (\d+)%/)?.[1])

const bin = join(out, 'Trial.app')
await part('machine', async () => ({
  cpu: await run('sysctl', '-n', 'machdep.cpu.brand_string'),
  cores: cpus().length,
  memoryGiB: Math.round(totalmem() / 2 ** 30),
  macos: await run('sw_vers', '-productVersion'),
  xcode: (await run('xcodebuild', '-version')).replace('\n', ' '),
  baguette: await run('baguette', '--version'),
}))
await part('build', async () => {
  mkdirSync(bin, { recursive: true })
  const sdk = await run('xcrun', '--sdk', 'iphonesimulator', '--show-sdk-path')
  const built = await timed(() =>
    run('xcrun', 'swiftc', '-parse-as-library', '-sdk', sdk, '-target', 'arm64-apple-ios18.0-simulator', join(here, 'app/Trial.swift'), '-o', join(bin, 'Trial')),
  )
  await run('cp', join(here, 'app/Info.plist'), join(bin, 'Info.plist'))
  await run('codesign', '--force', '--sign', '-', bin)
  return { ms: built.ms }
})

const { runtimes } = JSON.parse(await run('xcrun', 'simctl', 'list', 'runtimes', '--json')) as {
  runtimes: { identifier: string; name: string; isAvailable: boolean; platform: string; version: string; supportedDeviceTypes: { identifier: string; name: string }[] }[]
}
const runtime = runtimes
  .filter((one) => one.platform === 'iOS' && one.isAvailable)
  .sort((a, b) => a.version.localeCompare(b.version, 'en', { numeric: true }))
  .at(-1)!
const phone = runtime.supportedDeviceTypes
  .filter((one) => /^iPhone \d+ Pro$/.test(one.name))
  .sort((a, b) => a.name.localeCompare(b.name, 'en', { numeric: true }))
  .at(-1) ?? runtime.supportedDeviceTypes.find((one) => one.name.startsWith('iPhone'))!
say('device', { runtime: runtime.name, phone: phone.name, all: runtimes.map((one) => one.name) })

const devices: string[] = []
await part('making a simulator', async () => {
  const made = await timed(() => run('xcrun', 'simctl', 'create', 'althar-trial-0', phone.identifier, runtime.identifier))
  devices.push(made.value)
  return { ms: made.ms }
})

const boot = async (udid: string) => {
  const booted = await timed(() => run('baguette', 'boot', '--udid', udid))
  const ready = await timed(() => run('xcrun', 'simctl', 'bootstatus', udid))
  return { bootMs: booted.ms, thenReadyMs: ready.ms }
}
const install = async (udid: string) => {
  const installed = await timed(() => run('xcrun', 'simctl', 'install', udid, bin))
  const opened = await timed(() => run('baguette', 'launch', '--udid', udid, '--bundle-id', APP, '--relaunch', '--then-describe-ui'))
  return { installMs: installed.ms, openMs: opened.ms, screen: opened.value.slice(0, 600) }
}

const first = devices[0]!
await part('first boot', () => boot(first))
/* A simulator goes on setting itself up long after it says it has booted, and what is measured meanwhile is that. */
const settle = async (within: number) => {
  const from = performance.now()
  while (loadavg()[0]! > cpus().length && performance.now() - from < within) await sleep(5_000)
  return { ms: Math.round(performance.now() - from), load: loadavg()[0]!.toFixed(1) }
}
await part('settled', () => settle(420_000))
await part('install and open', () => install(first))

/* What a lead does: one command a step, each answering with what the screen says after it. */
await part('a lead adds an item', async () => {
  const filled = await timed(() => run('baguette', 'fill', '--udid', first, '--label', 'new-item', '--text', 'Crème fraîche'))
  const added = await timed(() => run('baguette', 'tap', '--udid', first, '--label', 'Add item', '--touch', '--then-describe-ui'))
  const read = await timed(() => run('baguette', 'describe-ui', '--udid', first, '--short'))
  const shot = await timed(() => run('baguette', 'screenshot', '--udid', first, '--output', join(out, 'added.jpg'), '--scale', '2'))
  return {
    worked: read.value.includes('Crème fraîche') && read.value.includes('2 to buy'),
    fillMs: filled.ms,
    tapMs: added.ms,
    readMs: read.ms,
    screenshotMs: shot.ms,
    filled: filled.value.slice(0, 300),
  }
})

/* The same from one process kept open, as Althar would hold it: an answer a line, with nothing to start each time. */
await part('a lead, in one session', async () => {
  const session = spawn('baguette', ['input', '--udid', first], { stdio: ['pipe', 'pipe', 'inherit'] })
  const lines = createInterface({ input: session.stdout })[Symbol.asyncIterator]()
  const ask = (what: unknown) =>
    timed(async () => {
      session.stdin.write(`${JSON.stringify(what)}\n`)
      const line = await Promise.race([lines.next(), sleep(20_000, null)])
      if (line === null) throw new Error(`no answer to ${JSON.stringify(what)}`)
      return String(line.value).slice(0, 200)
    })
  const steps = []
  for (const what of [
    { type: 'describe_ui', short: true },
    { type: 'fill', label: 'new-item', text: 'Milk', then_describe_ui: false },
    { type: 'tap', label: 'Add item', touch: true },
    { type: 'describe_ui', short: true },
    { type: 'tap', label: 'Add item', touch: true, then_describe_ui: true },
  ]) {
    const { ms, value } = await ask(what)
    steps.push({ asked: what.type, ms, ok: value.includes('"ok":true'), ...(value.includes('"ok":true') ? {} : { value }) })
  }
  session.kill()
  return steps
})

let server = spawn('baguette', ['serve', '--port', String(PORT), '--no-plugins'], { stdio: 'inherit' })
const get = (path: string, headers: Record<string, string> = {}, method = 'GET') =>
  new Promise<number>((resolve, reject) => {
    const asked = request({ host: '127.0.0.1', port: PORT, path, headers, method }, (answer) => {
      answer.resume()
      resolve(answer.statusCode ?? 0)
    })
    asked.on('error', reject)
    asked.end()
  })
const serving = async () => {
  const from = performance.now()
  while (performance.now() - from < 60_000) {
    if ((await get('/simulators.json').catch(() => 0)) === 200) return Math.round(performance.now() - from)
    await sleep(50)
  }
  throw new Error('the server never answered')
}
await part('server up', serving)
await part('who may reach the server', async () => ({
  plain: await get('/simulators.json'),
  otherHost: await get('/simulators.json', { host: 'evil.example' }),
  otherOrigin: await get(`/devices/${first}/input`, { origin: 'https://evil.example' }, 'POST'),
}))

const connect = async (udid: string, format: string, heard: (bytes: Uint8Array, when: number) => void) => {
  const socket = new WebSocket(`ws://127.0.0.1:${PORT}/devices/${udid}/stream?format=${format}`)
  socket.binaryType = 'arraybuffer'
  socket.addEventListener('message', (event) => {
    if (typeof event.data !== 'string') heard(new Uint8Array(event.data as ArrayBuffer), performance.now())
  })
  await new Promise((resolve, reject) => {
    socket.addEventListener('open', resolve, { once: true })
    socket.addEventListener('error', () => reject(new Error('the stream was refused')), { once: true })
  })
  return socket
}
const go = async (udid: string, screen: string) => {
  await run('baguette', 'launch', '--udid', udid, '--bundle-id', APP, '--relaunch')
  await sleep(2_000)
  await run('baguette', 'tap', '--udid', udid, '--label', screen)
  await sleep(1_500)
}

/** Ten seconds of H.264 with the whole screen moving: how many pictures, how evenly, and at what weight. */
const watch = async (udid: string, bps: number) => {
  const pictures: number[] = []
  let bytes = 0
  let firstMs: number | null = null
  const from = performance.now()
  const socket = await connect(udid, 'avcc', (data, when) => {
    firstMs ??= Math.round(when - from)
    if (data[0] !== 2 && data[0] !== 3) return
    pictures.push(when)
    bytes += data.length
  })
  socket.send(JSON.stringify({ type: 'set_bitrate', bps }))
  await sleep(2_000)
  pictures.length = 0
  bytes = 0
  await sleep(10_000)
  socket.close()
  const gaps = pictures.slice(1).map((when, i) => when - pictures[i]!).sort((a, b) => a - b)
  return { fps: pictures.length / 10, firstMs, gapP50: at(gaps, 0.5), gapP95: at(gaps, 0.95), gapMax: at(gaps, 1), mbps: Math.round((bytes * 8) / 1e5) / 100 }
}
await part('moving screen, 8 Mbit/s', async () => {
  await go(first, 'Motion')
  return watch(first, 8_000_000)
})
await part('moving screen, 3 Mbit/s', () => watch(first, 3_000_000))

/* A press to the first picture that differs. MJPEG skips pictures with nothing changed, so the next one is the press's. */
await part('press to picture', async () => {
  await go(first, 'Flash')
  const { screen } = JSON.parse(await run('baguette', 'describe-ui', '--udid', first)) as { screen: { width: number; height: number } }
  let next: ((when: number) => void) | null = null
  const socket = await connect(first, 'mjpeg', (_, when) => {
    next?.(when)
    next = null
  })
  await sleep(1_500)
  const took: number[] = []
  let missed = 0
  for (let i = 0; i < 30; i++) {
    const changed = new Promise<number>((resolve) => (next = resolve))
    const from = performance.now()
    const press = { x: screen.width / 2, y: screen.height / 2, width: screen.width, height: screen.height }
    socket.send(JSON.stringify({ type: 'touch1-down', ...press }))
    socket.send(JSON.stringify({ type: 'touch1-up', ...press }))
    const when = await Promise.race([changed, sleep(2_000, null)])
    if (when === null) missed++
    else took.push(when - from)
    await sleep(300)
  }
  socket.close()
  took.sort((a, b) => a - b)
  return { presses: 30, missed, p50: at(took, 0.5), p95: at(took, 0.95), max: at(took, 1) }
})

await part('memory of one', async () => ({ ...(await memoryOf(first)), freePercent: await freePercent() }))

await part('the server goes and comes back', async () => {
  server.kill('SIGKILL')
  await sleep(500)
  server = spawn('baguette', ['serve', '--port', String(PORT), '--no-plugins'], { stdio: 'inherit' })
  const upMs = await serving()
  const again = await watch(first, 8_000_000)
  return { upMs, stillRunning: (await run('xcrun', 'simctl', 'list', 'devices', 'booted')).includes(first), ...again }
})
/* What a second task costs beside the first: a copy of one that has set itself up already, booted with the first still on. */
await part('a second task', async () => {
  await run('xcrun', 'simctl', 'shutdown', first)
  const copied = await timed(() => run('xcrun', 'simctl', 'clone', first, 'althar-trial-copy'))
  devices.push(copied.value)
  const again = await boot(first)
  const settledFirst = await settle(120_000)
  const alone = await freePercent()
  const second = await boot(copied.value)
  const settledSecond = await settle(180_000)
  return { copyMs: copied.ms, again, settledFirst, alone, second, settledSecond, both: await freePercent(), memory: await memoryOf(copied.value) }
})

server.kill()
for (const udid of devices) {
  await run('xcrun', 'simctl', 'shutdown', udid).catch(() => '')
  await run('xcrun', 'simctl', 'delete', udid).catch(() => '')
}
writeFileSync(join(out, 'ios.json'), JSON.stringify(results, null, 2))
if (failures.length > 0) {
  console.error(`failed: ${failures.join(', ')}`)
  process.exitCode = 1
}
