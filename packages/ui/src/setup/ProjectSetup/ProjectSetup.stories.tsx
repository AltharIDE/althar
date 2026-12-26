import type { Meta, StoryObj } from '@storybook/react-vite'
import type { CSSProperties } from 'react'
import { fn } from 'storybook/test'

import { NewRepositoryFields, SetupDrop } from './ProjectSetup'

/* The parts a new project's way in is made of: where a folder is dropped, and a new repository's owner and name. */

const meta = {
  title: 'Setup/ProjectSetup',
  component: SetupDrop,
  args: { onChoose: fn() },
  // The project's own ink, which its settings are drawn in.
  decorators: [(Story) => <div style={{ width: 520, '--ink': 'var(--signal)' } as CSSProperties}>{Story()}</div>],
} satisfies Meta<typeof SetupDrop>
export default meta
type Story = StoryObj<typeof meta>

/** No folder chosen yet: where one is dropped, and the way to choose one. */
export const NoFolder: Story = {}

/** A folder held over it. */
export const FolderHeldOver: Story = { args: { over: true } }

/** A new repository on a code host: whose, its name, and who can see it; and what is wrong with the name, under it. */
export const NewRepositoryNamed: StoryObj<typeof NewRepositoryFields> = {
  render: () => (
    <NewRepositoryFields
      owners={[
        { id: 'mara', name: 'mara' },
        { id: 'kestrel', name: 'kestrel' },
      ]}
      owner="kestrel"
      onOwner={fn()}
      name="kestrel-web"
      onName={fn()}
      visibility="private"
      onVisibility={fn()}
      error="kestrel already has a repository named kestrel-web."
    />
  ),
}
