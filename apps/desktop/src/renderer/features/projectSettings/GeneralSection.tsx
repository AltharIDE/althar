import { useQuery } from '@tanstack/react-query'
import { useNavigate } from '@tanstack/react-router'

import type { ProjectInk as Inks } from '@althar/contracts'
import { Icon, type ProjectInk } from '@althar/ui/foundations'
import { Button } from '@althar/ui/primitives'
import { ProjectPulse, SettingGroup, SettingList, SettingRow } from '@althar/ui/setup'

import { canCall } from '../../data/client'
import { reads } from '../../data/reads'
import { useServices } from '../../data/Services'
import { shortFolder } from '../../shared/words/folders'
import { contractInk, kitInk } from '../../shared/words/inks'
import s from './GeneralSection.module.css'
import { HEADING } from './sections'
import type { ProjectSettingsModel } from './useProjectSettings'

/*
 * What a project is, and where it lives. At its head, the project shown back to itself: its mark and name, the name
 * changed in place, half a year of its merged work in its colour, and its inks as a strip to turn, each change kept at
 * once (ProjectPulse). Until its merged work is read, or where it couldn't be, its days are drawn empty and nothing is
 * counted. Under it, the computer that keeps it, and where its tasks' folders go. How its tasks start, go and end is
 * its Tasks.
 */

export function GeneralSection({
  model,
  seed,
  home,
}: {
  model: ProjectSettingsModel
  seed: string
  /** The computer it is kept on, as the person knows it: This Mac, or a home's name. */
  home: string
}) {
  const { client } = useServices()
  const navigate = useNavigate()
  // A home too old to have the read draws the days empty, as one that couldn't read them does.
  const pulse = useQuery({ ...reads(client).pulse(seed), enabled: canCall(client, 'GetProjectPulse') }).data
  // Another project's ink says whose it is, and can still be chosen.
  const taken: Partial<Record<ProjectInk, string>> = {}
  for (const [ink, project] of Object.entries(model.taken) as ReadonlyArray<[Inks, string | undefined]>)
    if (project !== undefined) taken[kitInk(ink)] = project
  const folders = model.project?.worktrees ?? null
  return (
    <>
      <ProjectPulse
        name={model.name ?? ''}
        seed={seed}
        ink={kitInk(model.ink ?? 'clay')}
        taken={taken}
        onRename={model.rename}
        onInk={(next) => model.setInk(contractInk(next))}
        days={pulse?.days ?? null}
        since={pulse === undefined ? null : new Date(pulse.since)}
        error={model.failed ?? undefined}
      />
      <SettingGroup title={text.lives} headingLevel={HEADING.part}>
        <SettingList>
          <SettingRow
            title={text.keptOn}
            note={
              <span className={s.computer}>
                <Icon name="computer" size={13} />
                {home}
              </span>
            }
            more={text.keptOnMore}
          >
            {() => (
              <Button
                variant="quiet"
                size="small"
                onClick={() => void navigate({ to: '/settings/$section', params: { section: 'computers' } })}
              >
                {text.computers}
              </Button>
            )}
          </SettingRow>
          <SettingRow
            title={text.folders}
            note={folders === null ? text.noFolders : <code className={s.path}>{shortFolder(folders)}</code>}
            more={text.foldersMore}
          >
            {() => null}
          </SettingRow>
        </SettingList>
      </SettingGroup>
    </>
  )
}

const text = {
  lives: 'Where it lives',
  keptOn: 'Kept on',
  keptOnMore:
    'The computer that keeps this project: its repositories, the folders its tasks work in, and the accounts its agents use. Its tasks can run on that computer’s workers too.',
  computers: 'Computers',
  folders: 'Task folders',
  noFolders: 'Made with its first task',
  foldersMore: 'Each task works in a folder of its own here, side by side, and it goes once the task is settled.',
}
