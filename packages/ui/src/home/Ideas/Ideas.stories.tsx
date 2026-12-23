import type { Meta, StoryObj } from '@storybook/react-vite'
import { useState } from 'react'
import { expect, fn, userEvent, within } from 'storybook/test'

import { IDEA_LONG, IDEAS_IN_A_PROJECT, IDEAS_ON_THIS_MAC } from '../../fixtures/home/ideas'
import { Button } from '../../primitives/Button/Button'
import { States, statesParameters } from '../../storybook/States'
import { Ideas } from './Ideas'

const meta = {
  title: 'Home/Ideas',
  component: Ideas,
  parameters: { layout: 'padded' },
  // The grid of states lays its cells out itself.
  decorators: [(Story, { parameters }) => (parameters.pseudo ? Story() : <div style={{ width: 680, padding: '32px 0' }}>{Story()}</div>)],
  args: { ideas: IDEAS_ON_THIS_MAC, resting: true, start: 0, onTake: fn() },
} satisfies Meta<typeof Ideas>
export default meta
type Story = StoryObj<typeof meta>

/** Something to ask, as the end of "Ask Althar to …", over the home's composer. Pressed, it goes to the composer. */
export const Default: Story = {
  play: async ({ canvasElement, args }) => {
    await userEvent.click(within(canvasElement).getByRole('button', { name: 'Ask Althar to free up space on this Mac' }))
    await expect(args.onTake).toHaveBeenCalledWith('free up space on this Mac')
  },
}

/** Every three seconds, to watch the morph: the words both share glide, the rest dissolve, the next blur in. */
export const Swapping: Story = { args: { every: 3000 } }

/** The pool for a project, picked again from the same draw when the place changes; press the button to change it. */
function Places(args: Parameters<typeof Ideas>[0]) {
  const [project, setProject] = useState(false)
  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 28, alignItems: 'center' }}>
      <Ideas {...args} ideas={project ? IDEAS_IN_A_PROJECT : IDEAS_ON_THIS_MAC} />
      <Button size="small" onClick={() => setProject((now) => !now)}>
        {project ? 'No project' : 'In Kestrel'}
      </Button>
    </div>
  )
}
export const PlaceChanges: Story = { render: (args) => <Places {...args} /> }

/** With nothing to take it, the sentence is only read. */
export const OnlyRead: Story = {
  args: { onTake: undefined },
  play: async ({ canvasElement }) => {
    await expect(within(canvasElement).queryByRole('button')).toBeNull()
    await expect(canvasElement.querySelector('p')).toHaveTextContent('Ask Althar to free up space on this Mac')
  },
}

/** A long idea takes two lines, balanced. */
export const Long: Story = { args: { ideas: [IDEA_LONG] } }

/** While something is written it stays as it is. */
export const Writing: Story = { args: { resting: false, every: 3000 } }

export const Dark: Story = { args: { every: 3000 }, globals: { theme: 'dark' } }

export const AllStates: Story = {
  parameters: statesParameters,
  render: (args) => (
    <States
      size="thread"
      cells={[
        { state: 'rest', node: <Ideas {...args} /> },
        { state: 'hover', node: <Ideas {...args} /> },
        { state: 'focus', node: <Ideas {...args} /> },
        { state: 'in a project', node: <Ideas {...args} ideas={IDEAS_IN_A_PROJECT} /> },
        { state: 'only read', node: <Ideas {...args} onTake={undefined} /> },
        { state: 'long', node: <Ideas {...args} ideas={[IDEA_LONG]} /> },
      ]}
    />
  ),
}
