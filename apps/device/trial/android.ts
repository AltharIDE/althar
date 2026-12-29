/*
 * The Android trial (DEV-164): the emulator on Linux, as Althar's workers have it, drawn and driven two ways: by
 * scrcpy's server, which encodes in the device, and by the emulator's own control, which gives the host its pictures. It needs the Android SDK with an emulator and a system image, KVM, Java and Node 24:
 *
 *   node apps/device/trial/android.ts <scrcpy-server> <its version> <system image> [folder for the results]
 */
import { type ChildProcess, execFile, spawn } from 'node:child_process'
import { mkdirSync, openSync, readFileSync, readdirSync, writeFileSync } from 'node:fs'
import { connect as connect2 } from 'node:http2'
import { type Socket, connect } from 'node:net'
import { cpus, freemem, totalmem } from 'node:os'
import { join, resolve as whole } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { promisify } from 'node:util'

const [scrcpy = '', version = '', image = '', out = 'trial-results'] = process.argv.slice(2)
const here = import.meta.dirname
const sdk = process.env.ANDROID_HOME ?? ''
const APP = 'dev.althar.trial'
const TASKS = 2
mkdirSync(out, { recursive: true })
// Said to both, as `avdmanager` and the emulator each look somewhere else for a device where it isn't.
process.env.ANDROID_AVD_HOME = whole(out, 'avd')
mkdirSync(process.env.ANDROID_AVD_HOME, { recursive: true })

const run = async (program: string, ...args: string[]) =>
  (await promisify(execFile)(program, args, { maxBuffer: 64 << 20, timeout: 240_000 })).stdout.trim()
const newest = (folder: string) =>
  join(folder, readdirSync(folder).sort((a, b) => a.localeCompare(b, 'en', { numeric: true })).at(-1)!)
const adb = join(sdk, 'platform-tools/adb')
const on = (port: number, ...args: string[]) => run(adb, '-s', `emulator-${port}`, ...args)
const timed = async <A>(what: () => Promise<A>) => {
  const from = performance.now()
  const value = await what()
  return { ms: Math.round(performance.now() - from), value }
}
const results: Record<string, unknown> = {}
const failures: string[] = []
const part = async (name: string, what: () => Promise<unknown>) => {
  try {
    results[name] = await what()
  } catch (error) {
    failures.push(name)
    results[name] = { failed: String(error).slice(0, 1_500) }
  }
  console.log(`${name}: ${JSON.stringify(results[name])}`)
}
const at = (sorted: readonly number[], share: number) =>
  sorted.length === 0 ? null : Math.round(sorted[Math.min(sorted.length - 1, Math.floor(sorted.length * share))]! * 10) / 10

const apk = join(out, 'trial.apk')
await part('machine', async () => ({
  cores: cpus().length,
  cpu: cpus()[0]?.model,
  memoryGiB: Math.round(totalmem() / 2 ** 30),
  emulator: (await run(join(sdk, 'emulator/emulator'), '-version')).split('\n')[0],
  image,
  scrcpy: version,
}))
await part('build', async () => {
  const tools = newest(join(sdk, 'build-tools'))
  const platform = join(newest(join(sdk, 'platforms')), 'android.jar')
  const work = join(out, 'build')
  mkdirSync(work, { recursive: true })
  const built = await timed(async () => {
    await run('javac', '--release', '17', '-cp', platform, '-d', work, join(here, 'android/src/dev/althar/trial/Main.java'))
    const classes = readdirSync(join(work, 'dev/althar/trial')).map((name) => join(work, 'dev/althar/trial', name))
    await run(join(tools, 'd8'), '--min-api', '30', '--lib', platform, '--output', work, ...classes)
    await run(join(tools, 'aapt2'), 'link', '-I', platform, '--manifest', join(here, 'android/AndroidManifest.xml'), '-o', join(work, 'bare.apk'))
    await run('zip', '-j', '-q', join(work, 'bare.apk'), join(work, 'classes.dex'))
    await run(join(tools, 'zipalign'), '-f', '4', join(work, 'bare.apk'), apk)
    await run('keytool', '-genkeypair', '-keystore', join(work, 'trial.keystore'), '-storepass', 'trialtrial', '-alias', 'trial', '-dname', 'CN=Trial', '-keyalg', 'RSA')
    await run(join(tools, 'apksigner'), 'sign', '--ks', join(work, 'trial.keystore'), '--ks-pass', 'pass:trialtrial', apk)
  })
  return { ms: built.ms }
})

const emulators = new Map<number, ChildProcess>()
const start = async (task: number, ...more: string[]) => {
  const port = 5554 + task * 2
  const name = `althar-trial-${task}`
  const log = join(out, `${name}.log`)
  const kept = openSync(log, 'w')
  const child = spawn(join(sdk, 'emulator/emulator'), ['-avd', name, '-port', String(port), '-no-window', '-no-audio', '-no-boot-anim', '-gpu', 'swiftshader', '-accel', 'on', '-memory', '2048', '-grpc', String(port + 3_000), ...more], { stdio: ['ignore', kept, kept] })
  emulators.set(port, child)
  const booted = await timed(async () => {
    const until = performance.now() + 180_000
    while ((await on(port, 'shell', 'getprop', 'sys.boot_completed').catch(() => '')) !== '1') {
      if (performance.now() > until || child.exitCode !== null) throw new Error(`${name} never booted (exit ${child.exitCode}): ${readFileSync(log, 'utf8').slice(-1_000)}`)
      await sleep(250)
    }
  })
  return { port, bootMs: booted.ms }
}
const make = (task: number) =>
  timed(() => run('sh', '-c', `echo no | "$0" create avd --force --name althar-trial-${task} --package "${image}" --device pixel_7`, join(sdk, 'cmdline-tools/latest/bin/avdmanager')))
const memoryOf = async (port: number) => {
  const rows = (await run('ps', '-axo', 'pid=,rss=,args=')).split('\n').filter((row) => /qemu-system/.test(row) && row.includes(`-port ${port}`))
  return { rssMiB: rows.map((row) => Math.round(Number(row.trim().split(/\s+/)[1]) / 1024)), freeGiB: Math.round(freemem() / 2 ** 27) / 8 }
}
const go = async (port: number, screen: string) => {
  await on(port, 'shell', 'am', 'force-stop', APP)
  await on(port, 'shell', 'am', 'start', '-W', '-n', `${APP}/.Main`, '--es', 'screen', screen)
  await sleep(2_000)
}

/** scrcpy's server on a device: each picture with its weight, and presses back. */
const open = async (port: number, bps: number, heard: (bytes: number, when: number) => void) => {
  await on(port, 'push', scrcpy, '/data/local/tmp/scrcpy.jar')
  const local = port + 20_000
  await on(port, 'forward', `tcp:${local}`, 'localabstract:scrcpy')
  const server = spawn(adb, ['-s', `emulator-${port}`, 'shell', 'CLASSPATH=/data/local/tmp/scrcpy.jar', 'app_process', '/', 'com.genymobile.scrcpy.Server', version, 'tunnel_forward=true', 'audio=false', 'control=true', 'send_device_meta=false', 'send_dummy_byte=false', 'send_codec_meta=false', `video_bit_rate=${bps}`, 'max_fps=60', 'cleanup=false'], { stdio: 'inherit' })
  await sleep(2_500)
  const socketTo = () =>
    new Promise<Socket>((resolve, reject) => {
      const socket = connect(local, '127.0.0.1', () => resolve(socket)).on('error', reject)
      socket.setNoDelay(true)
    })
  const video = await socketTo()
  let kept = Buffer.alloc(0)
  video.on('data', (chunk) => {
    const when = performance.now()
    kept = Buffer.concat([kept, chunk])
    while (kept.length >= 12 && kept.length >= 12 + kept.readUInt32BE(8)) {
      const size = kept.readUInt32BE(8)
      // The first bit is of a packet that sets the decoder up, and holds no picture.
      if ((kept[0]! & 0x80) === 0) heard(size, when)
      kept = kept.subarray(12 + size)
    }
  })
  const control = await socketTo()
  control.on('data', () => {})
  const touch = (action: 0 | 1, x: number, y: number, width: number, height: number) => {
    const message = Buffer.alloc(32)
    message.writeUInt8(2, 0)
    message.writeUInt8(action, 1)
    message.writeBigInt64BE(-2n, 2)
    message.writeInt32BE(x, 10)
    message.writeInt32BE(y, 14)
    message.writeUInt16BE(width, 18)
    message.writeUInt16BE(height, 20)
    message.writeUInt16BE(action === 0 ? 0xffff : 0, 22)
    control.write(message)
  }
  const close = async () => {
    video.destroy()
    control.destroy()
    server.kill()
    await sleep(500)
  }
  return { touch, close }
}
const watch = async (port: number, bps: number) => {
  const pictures: number[] = []
  let bytes = 0
  const stream = await open(port, bps, (size, when) => {
    pictures.push(when)
    bytes += size
  })
  await sleep(2_000)
  pictures.length = 0
  bytes = 0
  await sleep(10_000)
  const seen = [...pictures]
  const weight = bytes
  await stream.close()
  const gaps = seen.slice(1).map((when, i) => when - seen[i]!).sort((a, b) => a - b)
  return { fps: seen.length / 10, gapP50: at(gaps, 0.5), gapP95: at(gaps, 0.95), gapMax: at(gaps, 1), mbps: Math.round((weight * 8) / 1e5) / 100 }
}

let first = 5554
await part('making an emulator', async () => ({ ms: (await make(0)).ms }))
await part('first boot', async () => {
  const started = await start(0)
  first = started.port
  return started
})
if (failures.includes('first boot')) process.exit(1)
await part('install and open', async () => {
  await sleep(5_000)
  const installed = await timed(() => on(first, 'install', '-r', apk))
  const opened = await timed(() => on(first, 'shell', 'am', 'start', '-W', '-n', `${APP}/.Main`))
  return { installMs: installed.ms, openMs: opened.ms }
})

/* A lead's steps with what Android itself has: its tree of the screen, a press at a named element's middle, and typing. */
await part('a lead adds an item', async () => {
  await sleep(2_000)
  const read = () => timed(() => on(first, 'exec-out', 'sh', '-c', 'uiautomator dump /sdcard/ui.xml >/dev/null && cat /sdcard/ui.xml'))
  const press = (tree: string, name: string) => {
    const node = tree.match(/<node [^>]*>/g)?.find((one) => one.includes(`text="${name}"`) || one.includes(`hint="${name}"`))
    const box = node?.match(/bounds="\[(\d+),(\d+)\]\[(\d+),(\d+)\]"/)?.slice(1).map(Number)
    if (box === undefined) throw new Error(`no ${name} in ${tree.slice(0, 900)}`)
    return timed(() => on(first, 'shell', 'input', 'tap', String((box[0]! + box[2]!) / 2), String((box[1]! + box[3]!) / 2)))
  }
  const before = await read()
  const focused = await press(before.value, 'New item')
  const typed = await timed(() => on(first, 'shell', 'input', 'text', 'Creme'))
  const again = await read()
  const added = await press(again.value, 'Add item')
  const after = await read()
  const shot = await timed(() => on(first, 'shell', 'screencap', '-p', '/sdcard/shot.png'))
  await on(first, 'pull', '/sdcard/shot.png', join(out, 'android.png'))
  return { worked: after.value.includes('2 to buy') && after.value.includes('Creme'), readMs: [before.ms, again.ms, after.ms], tapMs: [focused.ms, added.ms], typeMs: typed.ms, screenshotMs: shot.ms }
})

/* The emulator's control (emulator_controller.proto) is gRPC: these are the few fields asked of it and read back, by number. */
const varint = (value: number) => {
  const bytes = []
  for (; value > 127; value = Math.floor(value / 128)) bytes.push((value % 128) | 128)
  return Buffer.from([...bytes, value])
}
const field = (number: number, value: number) => Buffer.concat([varint(number * 8), varint(value)])
const inner = (number: number, value: Buffer) => Buffer.concat([varint(number * 8 + 2), varint(value.length), value])
const framed = (message: Buffer) => {
  const head = Buffer.alloc(5)
  head.writeUInt32BE(message.length, 1)
  return Buffer.concat([head, message])
}
/** The picture's bytes in an `Image`: its fourth field. */
const pixelsOf = (message: Buffer) => {
  let from = 0
  const number = () => {
    let value = 0
    for (let scale = 1; ; scale *= 128) {
      const byte = message[from++]!
      value += (byte & 127) * scale
      if (byte < 128) return value
    }
  }
  while (from < message.length) {
    const key = number()
    if (key % 8 === 0) number()
    else if (key % 8 === 2) {
      const size = number()
      if (key >> 3 === 4) return message.subarray(from, from + size)
      from += size
    } else return null
  }
  return null
}
const control = (port: number, width: number, height: number, heard: (pixels: Buffer, when: number) => void) => {
  const session = connect2(`http://127.0.0.1:${port + 3_000}`)
  session.on('error', (error) => console.log(`control: ${error.message}`))
  const call = (name: string, message: Buffer) => {
    const stream = session.request({ ':method': 'POST', ':path': `/android.emulation.control.EmulatorController/${name}`, 'content-type': 'application/grpc', te: 'trailers' })
    stream.on('error', (error) => console.log(`${name}: ${error.message}`))
    stream.on('trailers', (said) => {
      if (said['grpc-status'] !== '0') console.log(`${name}: ${said['grpc-status']} ${said['grpc-message']}`)
    })
    stream.end(framed(message))
    return stream
  }
  let parts: Buffer[] = []
  let held = 0
  // RGB, a byte a colour.
  const pictures = call('streamScreenshot', Buffer.concat([field(1, 2), field(3, width), field(4, height)]))
  pictures.on('data', (chunk: Buffer) => {
    parts.push(chunk)
    held += chunk.length
    while (held >= 5) {
      if (parts[0]!.length < 5) parts = [Buffer.concat(parts)]
      const size = parts[0]!.readUInt32BE(1)
      if (held < 5 + size) return
      const all = Buffer.concat(parts)
      const pixels = pixelsOf(all.subarray(5, 5 + size))
      parts = [all.subarray(5 + size)]
      held -= 5 + size
      if (pixels !== null) heard(pixels, performance.now())
    }
  })
  const touch = (x: number, y: number, pressure: number) => call('sendTouch', inner(1, Buffer.concat([field(1, x), field(2, y), field(3, 0), field(4, pressure)]))).resume()
  return { touch, close: () => session.destroy() }
}
const sized = async (port: number, width: number, height: number, density: number) => {
  await on(port, 'shell', 'wm', 'size', `${width}x${height}`)
  await on(port, 'shell', 'wm', 'density', String(density))
  await sleep(3_000)
}
const watchHost = async (port: number, width: number, height: number) => {
  const pictures: number[] = []
  let last: Buffer | null = null
  const link = control(port, width, height, (pixels, when) => {
    // The same picture given twice is no new one.
    if (last === null || !last.equals(pixels)) pictures.push(when)
    last = Buffer.from(pixels)
  })
  await sleep(2_000)
  pictures.length = 0
  await on(port, 'shell', 'dumpsys', 'gfxinfo', APP, 'reset')
  await sleep(10_000)
  const seen = [...pictures]
  const drawn = Number((await on(port, 'shell', 'dumpsys', 'gfxinfo', APP)).match(/Total frames rendered: (\d+)/)?.[1])
  link.close()
  const gaps = seen.slice(1).map((when, i) => when - seen[i]!).sort((a, b) => a - b)
  return { fps: seen.length / 10, appDrewFps: drawn / 10, gapP50: at(gaps, 0.5), gapP95: at(gaps, 0.95), gapMax: at(gaps, 1) }
}
/** A press to the first picture whose middle has the other colour. */
const pressed = async (port: number, width: number, height: number) => {
  let colour = ''
  let next: ((when: number) => void) | null = null
  const link = control(port, width, height, (pixels, when) => {
    const middle = (Math.floor(height / 2) * width + Math.floor(width / 2)) * 3
    const now = pixels[middle]! > 200 && pixels[middle + 2]! < 60 ? 'red' : pixels[middle + 2]! > 200 && pixels[middle]! < 60 ? 'blue' : 'neither'
    if (now !== colour && now !== 'neither') {
      colour = now
      next?.(when)
      next = null
    }
  })
  await sleep(2_500)
  const started = colour
  const took: number[] = []
  let missed = 0
  for (let i = 0; i < 20; i++) {
    const changed = new Promise<number>((resolve) => (next = resolve))
    const from = performance.now()
    link.touch(width / 2, height / 2, 1)
    link.touch(width / 2, height / 2, 0)
    const when = await Promise.race([changed, sleep(2_000, null)])
    if (when === null) missed++
    else took.push(when - from)
    await sleep(250)
  }
  link.close()
  took.sort((a, b) => a - b)
  return { started, presses: 20, missed, p50: at(took, 0.5), p95: at(took, 0.95), max: at(took, 1) }
}
const SIZES = [
  [1080, 2400, 420],
  [540, 1200, 210],
] as const
for (const [width, height, density] of SIZES) {
  await part(`${width}x${height}, moving, encoded in the device`, async () => {
    await sized(first, width, height, density)
    await go(first, 'motion')
    return watch(first, 4_000_000)
  })
  await part(`${width}x${height}, moving, from the host`, () => watchHost(first, width, height))
  await part(`${width}x${height}, press to picture, from the host`, async () => {
    await go(first, 'flash')
    return pressed(first, width, height)
  })
}
/* What encoding on the host would then cost, on all its cores with nothing else at work. */
await part('encoding 540x1200 on the host', async () => {
  const encoded = await timed(() => run('ffmpeg', '-v', 'error', '-f', 'lavfi', '-i', 'testsrc2=size=540x1200:rate=30', '-frames:v', '600', '-c:v', 'libx264', '-preset', 'ultrafast', '-tune', 'zerolatency', '-f', 'null', '-'))
  return { fps: Math.round(600_000 / encoded.ms) }
})
await part('memory of one', () => memoryOf(first))
await part('a second task', async () => {
  const more = []
  for (let task = 1; task < TASKS; task++) more.push({ makeMs: (await make(task)).ms, ...(await start(task)) })
  for (const port of [...emulators.keys()].slice(1)) await on(port, 'install', '-r', apk)
  return more
})
await part('all moving at once', async () => {
  const ports = [...emulators.keys()]
  for (const port of ports) {
    await sized(port, 540, 1200, 210)
    await go(port, 'motion')
  }
  return { seen: await Promise.all(ports.map((port) => watchHost(port, 540, 1200))), memory: await Promise.all(ports.map(memoryOf)) }
})
/* Shut down it saves where it stood, so the next start of the same task's is not a boot. */
await part('started again from where it stood', async () => {
  const child = emulators.get(first)!
  const saved = await timed(async () => {
    await on(first, 'emu', 'kill')
    while (child.exitCode === null && child.signalCode === null) await sleep(100)
  })
  return { saveMs: saved.ms, ...(await start(0)) }
})

for (const port of emulators.keys()) await on(port, 'emu', 'kill').catch(() => '')
await sleep(3_000)
for (const child of emulators.values()) child.kill('SIGKILL')
writeFileSync(join(out, 'android.json'), JSON.stringify(results, null, 2))
if (failures.length > 0) console.error(`failed: ${failures.join(', ')}`)
process.exit(failures.length > 0 ? 1 : 0)
