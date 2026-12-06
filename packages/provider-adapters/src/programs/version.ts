import { execFile } from 'node:child_process'

import { Effect } from 'effect'

import { adapterNode, asNode } from '../processes/process'
import type { AgentDefinition } from '../registry/registry'

/*
 * An agent's own version, as its CLI says it (`claude --version`: "2.1.263
 * (Claude Code)"), for Settings to show under its name. Null where it has no
 * such command, or it doesn't answer.
 */

/**
 * The first version number in what a CLI printed. It starts where a run of
 * digits does, so a long run with no dot in it is read once, not again from
 * each of its digits.
 */
export const versionIn = (output: string): string | null => /(?:^|\D)(\d+\.\d+(?:\.\d+)?)/.exec(output)?.[1] ?? null

/** A version's major number: 2 for `2.0.29`; null where it isn't a version. */
export const majorOf = (version: string): number | null => {
  const major = /^(\d+)\./.exec(version)?.[1]
  return major === undefined ? null : Number(major)
}

export const agentVersion = (agent: AgentDefinition, node: string = adapterNode()): Effect.Effect<string | null> => {
  const spec = agent.version?.(node)
  if (spec === undefined) return Effect.succeed(null)
  return Effect.callback<string | null>((resume) => {
    // Its own environment too, as its status and sign-out have: an npm-installed one found off the PATH finds its Node by it.
    const env = { ...process.env, ...asNode(spec), ...spec.env }
    // A command that lives out on the device (a Flatpak's host) is run there, with what this assembled.
    const launched = spec.onDevice === undefined ? spec : spec.onDevice({ env })
    execFile(launched.command, [...launched.args], { timeout: 10_000, env, windowsHide: true }, (error, stdout) =>
      resume(Effect.succeed(error === null ? versionIn(stdout) : null)),
    )
  })
}
