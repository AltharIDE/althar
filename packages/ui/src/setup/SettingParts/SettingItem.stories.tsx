import type { Meta, StoryObj } from '@storybook/react-vite'
import { useState } from 'react'
import { expect, fn, userEvent, within } from 'storybook/test'

import { IconButton } from '../../primitives/IconButton/IconButton'
import { States, statesOn } from '../../storybook/States'
import { SettingDrill } from './SettingDrill'
import { SettingItem, SettingItems } from './SettingItem'

/* What a page keeps, as modules: repositories, what Run starts. */
function Repositories({ fresh }: { fresh?: string }) {
  const [open, setOpen] = useState<string | null>(null)
  if (open !== null)
    return (
      <SettingDrill title={open} back="Running" aside="Setup and teardown" onBack={() => setOpen(null)}>
        <p>What {open} does as a task's folder is made and goes.</p>
      </SettingDrill>
    )
  return (
    <SettingItems label="Repositories">
      {['kestrel', 'kestrel-mobile'].map((name) => (
        <SettingItem
          key={name}
          icon="folder"
          name={name}
          detail="2 commands · 1 file copied"
          aside="By an agent"
          onOpen={() => setOpen(name)}
          fresh={fresh === name}
        />
      ))}
      <SettingItem
        icon="terminal"
        name="Test"
        detail="bun run test"
        mono
        aside="kestrel"
        actions={<IconButton icon="close" label="Remove Test" size="small" onClick={fn()} />}
      />
    </SettingItems>
  )
}

const meta = {
  title: 'Setup/SettingItem',
  component: Repositories,
  parameters: { layout: 'padded' },
  decorators: [(Story) => <div style={{ maxWidth: 640 }}>{Story()}</div>],
} satisfies Meta<typeof Repositories>
export default meta
type Story = StoryObj<typeof meta>

/** Modules with a round picture; one that opens goes in, in place of the page, with a round way back. */
export const Default: Story = {
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await userEvent.click(c.getByRole('button', { name: /kestrel-mobile/ }))
    await expect(c.getByRole('heading', { name: 'kestrel-mobile' })).toBeVisible()
    await userEvent.click(c.getByRole('button', { name: 'Running' }))
    await expect(c.getByRole('list', { name: 'Repositories' })).toBeVisible()
  },
}

/** Just added: lit a moment where it landed. */
export const Fresh: Story = { args: { fresh: 'kestrel-mobile' } }

function Folding() {
  const [opened, setOpened] = useState(true)
  return (
    <SettingItems>
      <SettingItem
        icon="folder"
        name="kestrel"
        detail="Folds open under itself"
        onOpen={() => setOpened(!opened)}
        opened={opened}
        open={<p>What it holds, flat.</p>}
      />
    </SettingItems>
  )
}

/** One that folds open under itself, flat, rather than going in. */
export const Folds: Story = {
  render: () => <Folding />,
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    const head = c.getByRole('button', { name: /kestrel/ })
    await expect(head).toHaveAttribute('aria-expanded', 'true')
    await userEvent.click(head)
    await expect(head).toHaveAttribute('aria-expanded', 'false')
  },
}

const one = (name: string) => (
  <SettingItems>
    <SettingItem icon="folder" name={name} detail="2 commands" aside="By an agent" onOpen={fn()} />
  </SettingItems>
)

export const AllStates: Story = {
  parameters: statesOn({ hover: 'button', focus: 'button', pressed: 'button' }),
  render: () => (
    <States
      size="wide"
      cells={[
        { state: 'rest', node: one('kestrel') },
        { state: 'hover', node: one('kestrel') },
        { state: 'focus', node: one('kestrel') },
        { state: 'pressed', node: one('kestrel') },
        { state: 'long name', node: one('kestrel-with-a-very-long-name-that-runs-on-past-the-end-of-its-row') },
        {
          state: 'a mark, no open',
          node: (
            <SettingItems>
              <SettingItem mark={<span>K</span>} name="Kestrel" detail="github.com/kestrel/kestrel" />
            </SettingItems>
          ),
        },
      ]}
    />
  ),
}
