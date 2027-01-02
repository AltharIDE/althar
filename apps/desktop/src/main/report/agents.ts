import { agentFacts } from './mainFacts'

/*
 * What a report names of the agents with no runtime to ask, for a main process that isn't Node: the native app runs this
 * on the Node it ships and reads the line it prints (apps/native/crates/shell/src/report/store.rs).
 */

process.stdout.write(`${JSON.stringify(await agentFacts().catch(() => []))}\n`)
// An agent slow to say its version was given up on, and isn't waited for.
process.exit(0)
