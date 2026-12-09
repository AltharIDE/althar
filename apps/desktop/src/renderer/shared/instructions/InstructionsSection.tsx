import { INSTRUCTIONS_LENGTH } from '@althar/contracts'
import { type HeadingLevel, LinkButton } from '@althar/ui/primitives'
import { Instructions, InstructionsShown, SettingGroup } from '@althar/ui/setup'

import { PartPending, pendingText } from '../window/Pending'
import type { InstructionsModel } from './useInstructions'

/*
 * The person's own instructions (docs/decisions/the-persons-setup.md, "The
 * person's instructions"), as Settings shows those for every project and a
 * project's settings show its own. In a project's, those for every project
 * stand under its own, to read, as the agents are given them first, with
 * the way to Settings, where they are changed.
 */

export const instructionsText = {
  everywhere: {
    title: 'For every project',
    note: 'The coordinator and every task’s lead follow these from their next turn; reviewers don’t. A project’s own come after them, in its settings.',
  },
  project: {
    title: 'For this project',
    note: 'The coordinator and every task’s lead here follow these from their next turn, after your instructions for every project; reviewers don’t.',
  },
  others: {
    title: 'For every project',
    note: 'Given before those for this project.',
    edit: 'Edit in Settings',
  },
}

export function InstructionsSection({
  model,
  project = false,
  onEverywhere,
  headingLevel = 2,
}: {
  model: InstructionsModel
  /** A project's own: those for every project stand under them, to read. */
  project?: boolean
  /** Settings, where those for every project are changed. */
  onEverywhere?: () => void
  /** The rank of each part's heading, under the section's own. */
  headingLevel?: HeadingLevel
}) {
  if (model.kept === undefined) return <PartPending label={pendingText.page} />
  const words = project ? instructionsText.project : instructionsText.everywhere
  const everywhere = model.everywhere ?? ''
  return (
    <>
      <SettingGroup title={words.title} note={words.note} headingLevel={headingLevel}>
        <Instructions
          value={model.value}
          changed={model.changed}
          onChange={model.write}
          onSave={model.save}
          onCancel={model.cancel}
          limit={INSTRUCTIONS_LENGTH}
          {...(model.failed === null ? {} : { error: model.failed })}
        />
      </SettingGroup>
      {project && everywhere !== '' && (
        <SettingGroup
          title={instructionsText.others.title}
          note={instructionsText.others.note}
          headingLevel={headingLevel}
          {...(onEverywhere === undefined
            ? {}
            : { action: <LinkButton onClick={onEverywhere}>{instructionsText.others.edit}</LinkButton> })}
        >
          <InstructionsShown body={everywhere} />
        </SettingGroup>
      )}
    </>
  )
}
