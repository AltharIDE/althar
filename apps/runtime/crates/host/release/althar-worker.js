#!/usr/bin/env node
/*
 * `dist/althar-worker.js` in a worker's own release: its setup's commands, where the Rust runtime carries them out
 * (`bin/althar-runtime`). Every release is started alike, `node/bin/node dist/althar-worker.js …`, by the services installed
 * on a computer and by the release before it, whichever program that one is: so this stands where the TypeScript's did. It
 * becomes the runtime, in the same process, which systemd watches.
 */
import { dirname, join } from 'node:path'

const program = join(dirname(import.meta.dirname), 'bin', 'althar-runtime')
process.execve(program, [program, 'worker', ...process.argv.slice(2)], process.env)
