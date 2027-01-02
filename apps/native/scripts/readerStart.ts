/**
 * How long a computer takes to start what the runtime reads its store with, a worker with SQLite (persistence-sqlite's
 * readLane.ts), in ms: the first, those after it, and two at once. Run with Node:
 *
 *   node scripts/readerStart.ts
 */
import { performance } from 'node:perf_hooks'
import { Worker } from 'node:worker_threads'

const READER = `const { DatabaseSync } = require('node:sqlite')
const { parentPort } = require('node:worker_threads')
const db = new DatabaseSync(':memory:')
parentPort.on('message', () => parentPort.postMessage(db.prepare('SELECT 1').all()))`

const start = async () => {
  const from = performance.now()
  const worker = new Worker(READER, { eval: true, execArgv: [] })
  worker.postMessage('read')
  await new Promise((resolve, reject) => {
    worker.once('message', resolve)
    worker.once('error', reject)
  })
  const took = Math.round(performance.now() - from)
  await worker.terminate()
  return took
}

const [first, second, third] = [await start(), await start(), await start()]
const together = await Promise.all([start(), start()])
process.stdout.write(
  `A reader starts in ${first}, ${second} and ${third} ms; two at once in ${together.join(' and ')} ms (Node ${process.version})\n`,
)
