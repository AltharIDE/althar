import { existsSync, lstatSync, mkdirSync, readdirSync, readFileSync, readlinkSync, realpathSync, symlinkSync, unlinkSync } from 'node:fs'
import { dirname, join } from 'node:path'

import { eachSynced, keeperOf, SYNCED_AGENTS, type SyncedAgent } from '@althar/provider-adapters'

import { readKept, writeKept } from './records'

/*
 * One switch that keeps the person's skills the same in each of their
 * agents (docs/decisions/097, "Skills: a switch of their own"). A skill is a
 * folder with a `SKILL.md`, so there is nothing to translate and no secret
 * to carry: Althar links each skill into the other agents' folders, and the
 * skill stays where it is, so a change to it reaches every agent. It never
 * moves or copies one, and takes out only the links it made.
 *
 * It leaves alone what isn't the person's own folder: a plugin's skills
 * (they update with it), a repository's `.claude/skills`, and Althar's own,
 * which every role gets in Althar already; none of them is in the folders it
 * reads. Claude Code reads `~/.claude/skills`, Codex `~/.agents/skills`, and
 * OpenCode its own `~/.config/opencode/skills` and both of those.
 */

export interface SkillIo {
  readonly homeDir: string
  readonly env?: Readonly<Record<string, string | undefined>>
  /** Where Althar keeps its record. */
  readonly folder: string
  readonly now: () => string
}

/** Each agent's own folder of the person's skills, where a link to one goes, as its keeper says. */
export const skillFolders = (io: Pick<SkillIo, 'homeDir' | 'env'>): Readonly<Record<SyncedAgent, string>> =>
  eachSynced((agent) => keeperOf(agent).skills.at(io.homeDir, io.env))

/** The folders each agent reads skills from: its own, and the others' it reads too (OpenCode's both). */
const readsFrom = (folders: Readonly<Record<SyncedAgent, string>>): Readonly<Record<SyncedAgent, ReadonlyArray<string>>> =>
  eachSynced((agent) => [folders[agent], ...keeperOf(agent).skills.alsoReads.map((other) => folders[other])])

export interface SkillLink {
  readonly agent: SyncedAgent
  readonly name: string
  readonly link: string
  readonly target: string
  readonly at: string
  /** Where the person's own link pointed that this one is in the place of: it is pointed back as this one is taken out. */
  readonly before?: string | null
  /** Kept before it is made, and not known to be yet: Althar stopped part-way through it. */
  readonly began?: true
  /** Where Althar's own link went before, while this one is begun. */
  readonly was?: string
}

export interface SkillRecord {
  readonly on: boolean
  readonly linked: ReadonlyArray<SkillLink>
  readonly keptOut: Readonly<Record<SyncedAgent, ReadonlyArray<string>>>
  /** For one name with two versions: whose is linked into the others, or both kept as they are. */
  readonly picks: Readonly<Record<string, SyncedAgent | 'apart'>>
  /** What its last links couldn't do: said in Settings until they can. */
  readonly errors?: ReadonlyArray<string>
}

const NONE: Readonly<Record<SyncedAgent, ReadonlyArray<string>>> = eachSynced(() => [])
export const emptySkillRecord: SkillRecord = { on: false, linked: [], keptOut: NONE, picks: {} }

const FILE = 'skill-sync.json'

/** The record: an empty one where there is none yet. One that can't be read is an error, and nothing is written over it. */
export const readSkillRecord = (io: SkillIo): SkillRecord => ({
  ...emptySkillRecord,
  ...(readKept(io.folder, FILE) as Partial<SkillRecord> | undefined),
})

const writeSkillRecord = (io: SkillIo, record: SkillRecord) => writeKept(io.folder, FILE, record)

/** A skill in one folder: its name, where it really is, and what its `SKILL.md` says, to tell two versions apart. */
interface Found {
  readonly name: string
  readonly folder: string
  readonly real: string
  readonly text: string
}

const skillsIn = (folder: string): ReadonlyArray<Found> => {
  if (!existsSync(folder)) return []
  return readdirSync(folder).flatMap((name) => {
    const path = join(folder, name)
    try {
      const real = realpathSync(path)
      const text = readFileSync(join(real, 'SKILL.md'), 'utf8')
      return [{ name, folder, real, text }]
    } catch {
      return []
    }
  })
}

export type SkillHere = 'in' | 'linked' | 'missing' | 'out' | 'differs'

export type SkillSettle = {
  readonly kind: 'differs'
  readonly skill: string
  readonly versions: ReadonlyArray<{ readonly agent: SyncedAgent; readonly real: string; readonly link: boolean }>
}

export interface SkillPlan {
  readonly links: ReadonlyArray<{ readonly agent: SyncedAgent; readonly name: string; readonly target: string }>
  /** A link of the person's own, to the version not picked, that becomes a link to the one picked. */
  readonly relinks: ReadonlyArray<{ readonly agent: SyncedAgent; readonly name: string; readonly target: string }>
  readonly settle: ReadonlyArray<SkillSettle>
  readonly here: Readonly<Record<string, Readonly<Record<SyncedAgent, SkillHere>>>>
}

const ownerOf = (folders: Readonly<Record<SyncedAgent, string>>, folder: string): SyncedAgent =>
  SYNCED_AGENTS.find((agent) => folders[agent] === folder) ?? 'claude'

const isLink = (path: string) => {
  try {
    return lstatSync(path).isSymbolicLink()
  } catch {
    return false
  }
}

export const planSkills = (io: SkillIo, record: SkillRecord): SkillPlan => {
  const folders = skillFolders(io)
  const found = SYNCED_AGENTS.flatMap((agent) => skillsIn(folders[agent]))
  const names = [...new Set(found.map((each) => each.name))].sort()
  const reads = readsFrom(folders)
  const links: Array<SkillPlan['links'][number]> = []
  const relinks: Array<SkillPlan['relinks'][number]> = []
  const settle: Array<SkillSettle> = []
  const here: Record<string, Record<SyncedAgent, SkillHere>> = {}
  for (const name of names) {
    const copies = found.filter((each) => each.name === name)
    const versions = copies.filter(
      (one, index) => copies.findIndex((other) => other.real === one.real || other.text === one.text) === index,
    )
    const row = eachSynced((): SkillHere => 'missing')
    for (const agent of SYNCED_AGENTS) {
      const mine = record.linked.some((each) => each.agent === agent && each.name === name)
      if (copies.some((each) => reads[agent].includes(each.folder))) row[agent] = mine ? 'linked' : 'in'
      else if (record.keptOut[agent].includes(name)) row[agent] = 'out'
    }
    here[name] = row
    const pick = record.picks[name]
    if (pick === 'apart') continue
    let source = versions[0]
    if (versions.length > 1) {
      const picked = pick === undefined ? undefined : versions.find((each) => ownerOf(folders, each.folder) === pick)
      if (picked === undefined) {
        settle.push({
          kind: 'differs',
          skill: name,
          versions: versions.map((each) => ({
            agent: ownerOf(folders, each.folder),
            real: each.real,
            link: isLink(join(each.folder, name)),
          })),
        })
        for (const each of versions) row[ownerOf(folders, each.folder)] = 'differs'
        continue
      }
      source = picked
      // Only a link of the person's own can point elsewhere: a folder of theirs is never moved.
      for (const other of copies)
        if (
          other.real !== picked.real &&
          isLink(join(other.folder, name)) &&
          !record.keptOut[ownerOf(folders, other.folder)].includes(name)
        )
          relinks.push({ agent: ownerOf(folders, other.folder), name, target: picked.real })
    }
    if (source === undefined) continue
    for (const agent of SYNCED_AGENTS) if (row[agent] === 'missing') links.push({ agent, name, target: source.real })
  }
  return { links, relinks, settle, here }
}

const said = (error: unknown) => (error instanceof Error ? error.message : String(error))

/** Where a link points, as it says; undefined where there is none. */
const pointsAt = (link: string): string | undefined => (isLink(link) ? readlinkSync(link) : undefined)

/** Whether a link is still the one Althar made, however the system writes where it goes. */
const isMine = ({ link, target }: SkillLink): boolean => {
  if (pointsAt(link) === target) return true
  try {
    return isLink(link) && realpathSync(link) === realpathSync(target)
  } catch {
    return false
  }
}

/** Points a link elsewhere, or makes it: where that fails, it is as it was. */
const point = (link: string, target: string) => {
  const was = pointsAt(link)
  if (was !== undefined) unlinkSync(link)
  try {
    symlinkSync(target, link, 'dir')
  } catch (error) {
    if (was !== undefined) symlinkSync(was, link, 'dir')
    throw error
  }
}

const withoutLink = (record: SkillRecord, { agent, name }: Pick<SkillLink, 'agent' | 'name'>): SkillRecord => ({
  ...record,
  linked: record.linked.filter((each) => !(each.agent === agent && each.name === name)),
})

/** A link begun as Althar stopped: made, it is Althar's; taken out with nothing in its place, the person's is pointed back. */
const finished = (each: SkillLink): SkillLink | undefined => {
  const { began: _, was, ...link } = each
  if (isMine(each)) return link
  const back = was ?? each.before
  if (typeof back === 'string' && !isLink(each.link) && !existsSync(each.link)) {
    mkdirSync(dirname(each.link), { recursive: true })
    symlinkSync(back, each.link, 'dir')
  }
  return was !== undefined && pointsAt(each.link) === was ? { ...link, target: was } : undefined
}

/** What the person did to Althar's links since: one they took out is kept out there; one they pointed elsewhere is theirs, and their pick of it asked again. */
const tookIn = (found: SkillRecord): SkillRecord => {
  let record = found
  for (const each of found.linked) {
    if (each.began === true) {
      const link = finished(each)
      record =
        link === undefined ? withoutLink(record, each) : { ...record, linked: record.linked.map((one) => (one === each ? link : one)) }
      continue
    }
    if (isMine(each)) continue
    record = withoutLink(record, each)
    if (!isLink(each.link))
      record = { ...record, keptOut: { ...record.keptOut, [each.agent]: [...new Set([...record.keptOut[each.agent], each.name])] } }
    else if (record.picks[each.name] !== 'apart') {
      const { [each.name]: _, ...picks } = record.picks
      record = { ...record, picks }
    }
  }
  return record
}

/** Makes what the plan says, while the switch is on: each link in the agent's own folder; nothing else is touched. */
export const reconcileSkills = (io: SkillIo): { readonly record: SkillRecord; readonly errors: ReadonlyArray<string> } => {
  let record = tookIn(readSkillRecord(io))
  writeSkillRecord(io, record)
  if (!record.on) return { record, errors: [] }
  const folders = skillFolders(io)
  const plan = planSkills(io, record)
  const errors: Array<string> = []
  // One kept out that couldn't be taken back yet: tried again now, or said again.
  for (const each of record.linked)
    if (record.keptOut[each.agent].includes(each.name)) {
      const why = unlink(each)
      if (why === undefined) record = withoutLink(record, each)
      else errors.push(why)
    }
  for (const { agent, name, target } of [...plan.relinks, ...plan.links]) {
    const link = join(folders[agent], name)
    try {
      mkdirSync(folders[agent], { recursive: true })
      if (!isLink(link) && existsSync(link)) continue
      const mine = record.linked.find((each) => each.agent === agent && each.name === name)
      const before = mine === undefined ? pointsAt(link) : mine.before
      const made: SkillLink = { agent, name, link, target, at: io.now(), ...(typeof before === 'string' ? { before } : {}) }
      const others = withoutLink(record, made)
      // Kept before it is made: stopped part-way, what stood there is still known.
      writeSkillRecord(io, {
        ...others,
        linked: [...others.linked, { ...made, began: true, ...(mine === undefined ? {} : { was: mine.target }) }],
      })
      point(link, target)
      record = { ...others, linked: [...others.linked, made] }
    } catch (error) {
      errors.push(said(error))
    }
  }
  record = { ...record, errors }
  writeSkillRecord(io, record)
  return { record, errors }
}

/** Takes one link out, where it is still the one Althar made, and points one of the person's own back; why it couldn't, where it couldn't. */
const unlink = (each: SkillLink): string | undefined => {
  if (!isMine(each)) return undefined
  try {
    if (typeof each.before === 'string') point(each.link, each.before)
    else unlinkSync(each.link)
    return undefined
  } catch (error) {
    return said(error)
  }
}

/** How the switch stands, and what it would link: for Settings, which says a record that can't be read. */
export const skillState = (io: SkillIo): { readonly record: SkillRecord; readonly plan: SkillPlan } => {
  let record: SkillRecord
  try {
    record = readSkillRecord(io)
  } catch (error) {
    record = { ...emptySkillRecord, errors: [said(error)] }
  }
  return { record, plan: planSkills(io, record) }
}

export const turnSkillsOn = (io: SkillIo) => {
  writeSkillRecord(io, { ...readSkillRecord(io), on: true })
  return reconcileSkills(io)
}

/** Off: the links stay, the person's now, or come out; the skills themselves never move. One that couldn't come out stays Althar's, and is said. */
export const turnSkillsOff = (io: SkillIo, takeBack: boolean) => {
  const record = tookIn(readSkillRecord(io))
  const tried = takeBack ? record.linked.map((each) => ({ each, why: unlink(each) })) : []
  const kept = tried.flatMap(({ each, why }) => (why === undefined ? [] : [{ each, why }]))
  writeSkillRecord(io, { ...record, on: false, linked: kept.map(({ each }) => each), errors: kept.map(({ why }) => why) })
}

export const keepSkillOut = (io: SkillIo, agent: SyncedAgent, name: string) => {
  const record = tookIn(readSkillRecord(io))
  const mine = record.linked.find((each) => each.agent === agent && each.name === name)
  const why = mine === undefined ? undefined : unlink(mine)
  writeSkillRecord(io, {
    ...(mine === undefined || why !== undefined ? record : withoutLink(record, mine)),
    keptOut: { ...record.keptOut, [agent]: [...new Set([...record.keptOut[agent], name])] },
    errors: why === undefined ? [] : [why],
  })
}

export const putSkillBack = (io: SkillIo, agent: SyncedAgent, name: string) => {
  const record = readSkillRecord(io)
  writeSkillRecord(io, { ...record, keptOut: { ...record.keptOut, [agent]: record.keptOut[agent].filter((each) => each !== name) } })
  return reconcileSkills(io)
}

export const pickSkill = (io: SkillIo, name: string, way: SyncedAgent | 'apart') => {
  const record = readSkillRecord(io)
  writeSkillRecord(io, { ...record, picks: { ...record.picks, [name]: way } })
  return reconcileSkills(io)
}
