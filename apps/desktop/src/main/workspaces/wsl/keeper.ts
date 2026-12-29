import { spawn } from 'node:child_process'
import { win32 } from 'node:path'

import { wslCommandArguments, wslEnvironment, wslProgram } from '@althar/transport-node'

/*
 * WSL stops a distro soon after the last wsl.exe process in it ends, its services and all: a workspace's tasks with it.
 * So while Althar is open, a distro with a workspace Althar set up or opened in this run is kept running by one quiet
 * process of Althar's in it, ended as Althar quits or the workspace is forgotten. A distro is only ever started by the
 * person's own action (setting it up, opening its workspace); one already running is kept as Althar starts.
 */

export interface Kept {
  /** Still running: a keeper whose distro was stopped under it (`wsl --terminate`) is gone, and a new one is started. */
  readonly alive: () => boolean
  readonly stop: () => void
  readonly ended: (listener: () => void) => void
}
export type StartKeeper = (distro: string) => Kept

/** wsl.exe, sleeping in the distro until stopped: its process tree goes with it. */
export const nativeKeeper: StartKeeper = (distro) => {
  const child = spawn(wslProgram(), [...wslCommandArguments({ distro }, ['/bin/sh', '-c', 'exec sleep 2147483647'])], {
    env: wslEnvironment(process.env),
    windowsHide: true,
    stdio: 'ignore',
  })
  let ended = false
  child.on('error', () => {
    ended = true
  })
  child.on('exit', () => {
    ended = true
  })
  return {
    alive: () => !ended,
    stop: () => {
      if (child.exitCode !== null || child.pid === undefined) return
      // The wsl.exe and whatever it started, as setup stops a program it ran.
      spawn(win32.join(process.env.SystemRoot ?? 'C:\\Windows', 'System32', 'taskkill.exe'), ['/PID', String(child.pid), '/T', '/F'], {
        windowsHide: true,
        stdio: 'ignore',
      }).on('error', () => child.kill())
    },
    ended: (listener) => {
      child.once('exit', listener)
      child.once('error', listener)
    },
  }
}

/** One keeper a distro, at most: started on the person's action, gone when it ends (`wsl --shutdown`), as Althar quits, or as asked. */
export const wslKeepers = (start: StartKeeper = nativeKeeper) => {
  const kept = new Map<string, Kept>()
  let stopping = false
  return {
    keep: (distro: string) => {
      if (stopping || kept.get(distro)?.alive() === true) return
      try {
        const one = start(distro)
        kept.set(distro, one)
        one.ended(() => {
          if (kept.get(distro) === one) kept.delete(distro)
        })
      } catch {
        // Without it the distro still runs while a window or a setup is in it.
      }
    },
    release: (distro: string) => {
      kept.get(distro)?.stop()
      kept.delete(distro)
    },
    keeps: (distro: string) => kept.get(distro)?.alive() === true,
    stop: () => {
      stopping = true
      for (const one of kept.values()) one.stop()
      kept.clear()
    },
  }
}
export type WslKeepers = ReturnType<typeof wslKeepers>
