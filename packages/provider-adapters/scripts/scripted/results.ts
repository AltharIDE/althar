/*
 * What a run of the scripted tests found, as it is written (`results.json`) and as it is read: a table, and what
 * differs between two of them.
 */
import type { Measured } from './probes'

/** 5 of 5 passes. Fewer is flaky, never a pass; none is a failure. */
export type Verdict = 'pass' | 'flaky' | 'fail'

export const verdictOf = (passes: number, runs: number): Verdict => (passes === runs && runs > 0 ? 'pass' : passes === 0 ? 'fail' : 'flaky')

export interface ProbeResult {
  readonly id: string
  readonly title: string
  readonly passesWhen: string
  readonly verdict: Verdict
  readonly passes: number
  readonly runs: number
  /** What each run measured, in order. */
  readonly values: ReadonlyArray<Measured>
  /** Why its failed runs failed, each said once. */
  readonly whys: ReadonlyArray<string>
}

export interface AgentResult {
  readonly id: string
  readonly name: string
  /** What its own `--version` said. */
  readonly version: string | null
  /** How the copy run was pinned. */
  readonly pinned: string | null
  /** Why none of it ran, where none did. */
  readonly notTestable?: string
  /** What the registry already says it lacks. */
  readonly knownGaps: ReadonlyArray<string>
  readonly probes: ReadonlyArray<ProbeResult>
}

export interface Results {
  readonly schema: 1
  /** ISO 8601, UTC. */
  readonly date: string
  readonly althar: { readonly commit: string; readonly changed: boolean }
  readonly os: { readonly platform: string; readonly release: string; readonly arch: string }
  readonly runs: number
  readonly agents: ReadonlyArray<AgentResult>
}

const median = (numbers: ReadonlyArray<number>) => numbers.toSorted((a, b) => a - b)[Math.floor(numbers.length / 2)]

/** What a probe measured, in a few words: each value that was the same every run, and the median of a time. */
export const measured = (probe: ProbeResult): string => {
  const names = [...new Set(probe.values.flatMap((values) => Object.keys(values)))].filter(
    (name) => name !== 'failed' && name !== 'message',
  )
  return names
    .flatMap((name) => {
      const seen = probe.values.map((values) => values[name]).filter((value) => value !== undefined)
      if (name === 'ms') return [`${median(seen.filter((value) => typeof value === 'number'))} ms`]
      const distinct = [...new Set(seen.map(String))]
      return [`${name} ${distinct.join('/')}`]
    })
    .join(', ')
}

const row = (cells: ReadonlyArray<string>) => `| ${cells.map((cell) => cell.replaceAll('|', '\\|').replaceAll('\n', ' ')).join(' | ')} |`

/** The results as Markdown: a table for each agent, a probe a row. */
export const table = (results: Results): string =>
  [
    `Scripted agent tests, ${results.date.slice(0, 16).replace('T', ' ')} UTC, Althar ${results.althar.commit.slice(0, 10)}${results.althar.changed ? ' with changes' : ''}, ${results.os.platform} ${results.os.arch} ${results.os.release}, ${results.runs} runs each`,
    ...results.agents.map((agent) =>
      agent.notTestable !== undefined
        ? `\n## ${agent.name}\n\nNot testable: ${agent.notTestable}`
        : [
            `\n## ${agent.name} ${agent.version ?? ''} (${agent.pinned ?? ''})\n`,
            row(['Probe', 'Verdict', 'Passes', 'Measured', 'Why']),
            row(['---', '---', '---', '---', '---']),
            ...agent.probes.map((probe) =>
              row([probe.title, probe.verdict, `${probe.passes}/${probe.runs}`, measured(probe), probe.whys.join('; ')]),
            ),
          ].join('\n'),
    ),
  ].join('\n')

/** What differs between two results, an agent's probe a line: what broke, what got better, what is new or gone. */
export const compared = (before: Results, after: Results): string => {
  const rank = { fail: 0, flaky: 1, pass: 2 } as const
  const said: Array<string> = []
  const count = { broke: 0, better: 0, same: 0 }
  for (const agent of after.agents) {
    const was = before.agents.find((one) => one.id === agent.id)
    if (was === undefined) {
      said.push(`new      ${agent.name}: not in the first`)
      continue
    }
    if (was.version !== agent.version) said.push(`version  ${agent.name}: ${was.version ?? 'none'} → ${agent.version ?? 'none'}`)
    if (was.notTestable !== agent.notTestable)
      said.push(`${agent.notTestable === undefined ? 'better  ' : 'broke   '} ${agent.name}: ${agent.notTestable ?? 'now testable'}`)
    for (const probe of agent.probes) {
      const old = was.probes.find((one) => one.id === probe.id)
      if (old === undefined) {
        said.push(`new      ${agent.name}, ${probe.title}: ${probe.verdict} ${probe.passes}/${probe.runs}`)
        continue
      }
      const moved = rank[probe.verdict] - rank[old.verdict]
      if (moved === 0) {
        count.same += 1
        continue
      }
      count[moved < 0 ? 'broke' : 'better'] += 1
      said.push(
        `${moved < 0 ? 'broke   ' : 'better  '} ${agent.name}, ${probe.title}: ${old.verdict} ${old.passes}/${old.runs} → ${probe.verdict} ${probe.passes}/${probe.runs}${probe.whys.length === 0 ? '' : ` (${probe.whys.join('; ')})`}`,
      )
    }
    for (const old of was.probes) if (!agent.probes.some((one) => one.id === old.id)) said.push(`gone     ${agent.name}, ${old.title}`)
  }
  for (const was of before.agents) if (!after.agents.some((one) => one.id === was.id)) said.push(`gone     ${was.name}`)
  return [...said, `${count.broke} broke, ${count.better} got better, ${count.same} the same.`].join('\n')
}
