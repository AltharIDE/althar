import { mkdirSync } from 'node:fs'
import { hostname } from 'node:os'
import { join, resolve } from 'node:path'
import { createInterface } from 'node:readline'

import { agents, signInStatus } from '@althar/provider-adapters'
import { backupsIn, databaseIn } from '@althar/runtime/locations'
import { Cause, Effect, Exit, Logger, Queue, References } from 'effect'

import { defaultProfile, parseOptions, taskFoldersFor, USAGE } from './local/options'
import { localSession, startFailure, startLocal } from './local/local'
import { logFile, terminalLogger } from './terminal/logs'
import { attachmentFailure, runAttachment } from './attachment/attachment'
import { ATTACH_USAGE, parseAttachmentOptions } from './attachment/attachmentOptions'
import { exitWhenWritten, terminalWrite } from './terminal/terminalWrite'

if (process.argv[2] === 'workers') {
  const { runWorkers, WORKER_USAGE } = await import('./workers/workers')
  const stop = new AbortController()
  const disconnect = () => stop.abort()
  process.once('SIGINT', disconnect)
  process.once('SIGTERM', disconnect)
  try {
    const command = runWorkers(process.argv.slice(3), {
      profile: defaultProfile(process.env, process.platform),
      worktrees: taskFoldersFor(process.env),
    })
    const exit = await Effect.runPromiseExit(command, { signal: stop.signal })
    if (Exit.isSuccess(exit)) process.stdout.write(exit.value + '\n')
    else if (Cause.hasInterruptsOnly(exit.cause)) process.exitCode = 130
    else {
      process.stderr.write(attachmentFailure(Cause.squash(exit.cause)) + '\n')
      process.exitCode = 1
    }
  } catch (error) {
    process.stderr.write(`${attachmentFailure(error)}\n\n${WORKER_USAGE}\n`)
    process.exitCode = 2
  } finally {
    process.off('SIGINT', disconnect)
    process.off('SIGTERM', disconnect)
  }
  await exitWhenWritten(typeof process.exitCode === 'number' ? process.exitCode : 0)
}

if (process.argv[2] === 'attach' || process.argv[2] === 'inspect') {
  const stop = new AbortController()
  const disconnect = () => stop.abort()
  process.once('SIGINT', disconnect)
  process.once('SIGTERM', disconnect)
  let code = 0
  try {
    const attachment = parseAttachmentOptions(process.argv.slice(2))
    const exit = await Effect.runPromiseExit(
      runAttachment(attachment, {
        input: process.stdin,
        write: (text) => terminalWrite(process.stdout, text),
      }),
      { signal: stop.signal },
    )
    if (Exit.isFailure(exit) && !Cause.hasInterruptsOnly(exit.cause)) {
      process.stderr.write(`${attachmentFailure(Cause.squash(exit.cause))}\n`)
      code = 1
    }
  } catch (error) {
    process.stderr.write(`${attachmentFailure(error)}\n\n${ATTACH_USAGE}\n`)
    code = 2
  } finally {
    process.off('SIGINT', disconnect)
    process.off('SIGTERM', disconnect)
  }
  await exitWhenWritten(code)
}

const write = (text: string) => {
  if (text !== '') process.stdout.write(text)
}

const parsed = parseOptions(process.argv.slice(2), {
  profile: defaultProfile(process.env, process.platform),
  worktrees: taskFoldersFor(process.env),
})
if ('error' in parsed) {
  process.stderr.write(`${parsed.error}\n\n${USAGE}\n`)
  process.exit(2)
}
const { options } = parsed

/** The agent's own sign-in, checked before anything starts (docs/architecture/03). */
const signedIn = (agentId: string) =>
  Effect.gen(function* () {
    const agent = Object.values(agents).find((entry) => entry.id === agentId)
    if (agent === undefined) return yield* Effect.fail(`There is no agent ${agentId}. The agents are ${Object.keys(agents).join(', ')}.`)
    if ((yield* signInStatus(agent)) === 'signed_out')
      return yield* Effect.fail(`${agent.name} is not signed in. Run: ${agent.signIn.login}`)
  })

mkdirSync(options.profile, { recursive: true })
/* The CLI's log, beside the app's in the profile: the runtime's warnings and errors, with the causes the terminal leaves out (terminal/logs.ts). */
const log = logFile(join(options.profile, 'logs'))
/* The runtime this process starts for its task, served to it over a port as a window is (local/local.ts). */
const local = startLocal({
  database: databaseIn(options.profile),
  // A copy of the store before an update migrates it, as the app keeps them, in the same profile.
  backups: backupsIn(options.profile),
  worktreeRoot: options.worktrees,
  accountsRoot: join(options.profile, 'accounts'),
  // What commands print and the pictures agents hand back, as the app keeps them, in the same profile.
  artifactsRoot: join(options.profile, 'artifacts'),
  // Skills a task's lead is given, as the app keeps them: what the person added from GitHub. Althar ships none.
  skills: { root: join(options.profile, 'skills') },
  appVersion: '0.0.0',
  deviceName: hostname(),
  // A release: a move a lifecycle forbids is logged and made, never refused, whatever the environment says.
  release: true,
})

const lines = Effect.runSync(Queue.unbounded<string>())
const input = createInterface({ input: process.stdin })
input.on('line', (line) => Queue.offerUnsafe(lines, line))
input.on('close', () => Queue.offerUnsafe(lines, '/quit'))

const stop = new AbortController()
process.once('SIGINT', () => {
  write('\nStopping the session…\n')
  stop.abort()
})

const exit = await Effect.runPromiseExit(
  Effect.andThen(
    signedIn(options.agent),
    Effect.scoped(
      Effect.flatMap(local, (started) =>
        localSession(started, { ...options, folder: resolve(options.folder) }, { lines, write }, signedIn).pipe(
          Effect.ensuring(Effect.sync(() => input.close())),
        ),
      ),
    ),
  ).pipe(
    // The runtime notes each turn's start and end for the app's log; the terminal shows the thread, and only warnings beside it.
    Effect.provideService(References.MinimumLogLevel, 'Warn'),
    Effect.provide(Logger.layer([terminalLogger, log.logger])),
  ),
  { signal: stop.signal },
)
// What the session said last goes out before the process does, as a pipe may hold it yet.
const failed = Exit.isFailure(exit) && !Cause.hasInterruptsOnly(exit.cause)
if (failed) process.stderr.write(`${startFailure(exit.cause, options.profile)}\n`)
await exitWhenWritten(failed ? 1 : 0)
