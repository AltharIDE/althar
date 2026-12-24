import { setTimeout as sleep } from 'node:timers/promises'

/** For looking at what a system does before a spec says what it should: some time gone by. */
export const waits = (ms: number) => sleep(ms)

/** Whether something came to be so within some time. */
export const within = async (ms: number, so: () => Promise<boolean>): Promise<boolean> => {
  for (const by = performance.now() + ms; performance.now() < by; await sleep(200)) if (await so()) return true
  return false
}
