/*
 * The scripted agent tests, in one command: each agent named (the three of this round where none is), each probe a
 * number of times, one agent and one run at a time. It writes what it measured as JSON and prints it as a table.
 *
 *   bun run scripted                          # OpenCode, Qwen Code and Copilot CLI, each probe 5 times
 *   bun run scripted opencode --runs 2        # one agent, fewer runs
 *   bun run scripted --probes reject,allow    # some probes
 *   bun run scripted --out /tmp/results.json  # where the results go (default .scripted/results.json)
 *   bun run scripted copilot --add            # into the results already there: its agents and probes replace theirs
 *
 * It uses no account and no key: the agents are pinned copies of the tests' own (`install.ts`), each run in a home
 * made for it, and their model is the stand-in on this computer.
 */
import { execFileSync, spawnSync } from 'node:child_process'
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { arch, platform, release } from 'node:os'
import { dirname, join } from 'node:path'

import { versionIn } from '../../src/programs/version'
import { type AgentId, agents } from '../../src/registry/registry'
import { WORK } from './install'
import { type Outcome, probes } from './probes'
import { type AgentResult, type ProbeResult, type Results, table, verdictOf } from './results'
import { notYet } from './standIns'
import { leaveThePersonsEnvironment, node, subjectOf } from './subject'

const ROUND: ReadonlyArray<AgentId> = ['opencode', 'qwen-code', 'copilot']

const flag = (name: string): string | undefined => {
  const at = process.argv.indexOf(`--${name}`)
  return at === -1 ? undefined : process.argv[at + 1]
}
const named = process.argv
  .slice(2)
  .filter((arg, index, all) => !arg.startsWith('--') && !['--runs', '--probes', '--out'].includes(all[index - 1] ?? ''))
const runs = Number(flag('runs') ?? 5)
const only = flag('probes')?.split(',')
const out = flag('out') ?? join(WORK, 'results.json')

const say = (line: string) => process.stderr.write(`${line}\n`)

// Asked of git before the environment is cut down: the commit this ran at, and whether the folder had more.
const git = (...args: ReadonlyArray<string>) => {
  try {
    return execFileSync('git', [...args], { encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] }).trim()
  } catch {
    return ''
  }
}
const althar = { commit: git('rev-parse', 'HEAD'), changed: git('status', '--porcelain') !== '' }

const home = leaveThePersonsEnvironment()

const one = async (id: AgentId): Promise<AgentResult> => {
  const definition = agents[id]
  const base = { id, name: definition.name, knownGaps: definition.knownGaps }
  const subject = await subjectOf(id).catch((error: unknown) => (error instanceof Error ? error : new Error(String(error))))
  if (subject === undefined || subject instanceof Error)
    return {
      ...base,
      version: null,
      pinned: null,
      notTestable: subject instanceof Error ? `It couldn’t be installed: ${subject.message}` : (notYet[id] ?? 'It has no stand-in yet.'),
      probes: [],
    }
  let version: string | null = null
  try {
    const asks = subject.definition.version?.(node())
    if (asks !== undefined) {
      const printed = spawnSync(asks.command, [...asks.args], { encoding: 'utf8', timeout: 60_000, env: { ...process.env, ...asks.env } })
      version = versionIn(`${printed.stdout}\n${printed.stderr}`)
    }
  } catch {
    version = null
  }
  say(`\n${definition.name} ${version ?? subject.installed.pinned}`)
  const results: Array<ProbeResult> = []
  for (const probe of probes) {
    if (only !== undefined && !only.includes(probe.id)) continue
    const outcomes: Array<Outcome> = []
    for (let run = 0; run < runs; run += 1) {
      const outcome = await probe
        .run(subject)
        .catch((error: unknown): Outcome => ({ pass: false, values: {}, why: error instanceof Error ? error.message : String(error) }))
      outcomes.push(outcome)
      process.stderr.write(outcome.pass ? '.' : 'x')
    }
    const passes = outcomes.filter((outcome) => outcome.pass).length
    const result: ProbeResult = {
      id: probe.id,
      title: probe.title,
      passesWhen: probe.passes,
      verdict: verdictOf(passes, runs),
      passes,
      runs,
      values: outcomes.map((outcome) => outcome.values),
      whys: [...new Set(outcomes.flatMap((outcome) => (outcome.why === undefined ? [] : [outcome.why])))],
    }
    results.push(result)
    say(` ${probe.title}: ${result.verdict} ${passes}/${runs}${result.whys.length === 0 ? '' : ` (${result.whys.join(' | ')})`}`)
  }
  return { ...base, version, pinned: subject.installed.pinned, probes: results }
}

const ids = (named.length === 0 ? ROUND : named).map((id) => {
  if (!(id in agents)) throw new Error(`No agent ${id}. The registry has: ${Object.keys(agents).join(', ')}.`)
  return id as AgentId
})

const results: Results = {
  schema: 1,
  date: new Date().toISOString(),
  althar,
  os: { platform: platform(), release: release(), arch: arch() },
  runs,
  agents: [],
}
const ran: Array<AgentResult> = []
for (const id of ids) ran.push(await one(id))

// Into the results already there, where asked: a long round can be run an agent, or a few probes, at a time.
const kept: ReadonlyArray<AgentResult> =
  process.argv.includes('--add') && existsSync(out) ? (JSON.parse(readFileSync(out, 'utf8')) as Results).agents : []
const order = probes.map((probe) => probe.id)
const merged = (was: AgentResult | undefined, now: AgentResult): AgentResult =>
  was === undefined || now.notTestable !== undefined
    ? now
    : {
        ...now,
        probes: [...was.probes.filter((old) => !now.probes.some((probe) => probe.id === old.id)), ...now.probes].toSorted(
          (a, b) => order.indexOf(a.id) - order.indexOf(b.id),
        ),
      }
;(results.agents as Array<AgentResult>).push(
  ...kept.filter((was) => !ran.some((now) => now.id === was.id)),
  ...ran.map((now) =>
    merged(
      kept.find((was) => was.id === now.id),
      now,
    ),
  ),
)

mkdirSync(dirname(out), { recursive: true })
writeFileSync(out, `${JSON.stringify(results, null, 2)}\n`)
rmSync(home, { recursive: true, force: true })
process.stdout.write(`\n${table(results)}\n\nWritten to ${out}\n`)
process.exit(0)
