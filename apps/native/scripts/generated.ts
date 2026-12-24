/*
 * Whether every file the native app generates from the TypeScript sources and keeps in the repository is what its generator
 * would write now: each `<name>:check` of package.json, all of them whatever the first said, and then each that isn't, with the
 * command that mends it. On main after a merge it is what says so (native-generated.yml), as no pull request of the Electron
 * app's waits for it (DEVELOPMENT.md, "Changes and CI").
 *
 *   bun apps/native/scripts/generated.ts
 */
import { spawnSync } from 'node:child_process'
import { appendFileSync, readFileSync } from 'node:fs'
import { join } from 'node:path'

const native = join(import.meta.dirname, '..')
const { scripts } = JSON.parse(readFileSync(join(native, 'package.json'), 'utf8')) as { readonly scripts: Record<string, string> }

/** Written where they are needed and kept in no repository, so nothing of theirs can be stale. */
const NOT_KEPT = ['stories', 'plays']
/** This itself. */
const SELF = 'generated'

const names = Object.keys(scripts).flatMap((name) => (name.endsWith(':check') ? [name.slice(0, -':check'.length)] : []))
const kept = names.filter((name) => name !== SELF && !NOT_KEPT.includes(name))
if (kept.length === 0) throw new Error('package.json has no `:check` of a generated file.')

const stale = kept.filter((name) => {
  process.stdout.write(`== ${name}\n`)
  return spawnSync('bun', ['run', `${name}:check`], { cwd: native, stdio: 'inherit' }).status !== 0
})
const mends = stale.map((name) => `cd apps/native && bun run ${name}`)

process.stdout.write(
  stale.length === 0 ? `\nEach is current: ${kept.join(', ')}.\n` : `\nNot what their sources would make now:\n${mends.join('\n')}\n`,
)
if (process.env.GITHUB_ACTIONS === 'true')
  for (const [at, name] of stale.entries())
    process.stdout.write(
      `::error title=The native app's ${name} is stale::Run \`${mends[at]}\` and commit what it writes. Where it stops instead, its log says at what.\n`,
    )
const { GITHUB_STEP_SUMMARY: summary } = process.env
if (summary !== undefined && stale.length > 0)
  appendFileSync(
    summary,
    `The native app's generated files that are stale, and what mends each:\n\n\`\`\`sh\n${mends.join('\n')}\n\`\`\`\n`,
  )
process.exit(stale.length === 0 ? 0 : 1)
