import type { Meta, StoryObj } from '@storybook/react-vite'
import { useState } from 'react'
import { expect, fn, userEvent, waitFor, within } from 'storybook/test'

import { ChatModel } from '../../fixtures/home/HomeAsk'
import { HALYARD, PROJECT_LIST } from '../../fixtures/home/home'
import { States, statesParameters } from '../../storybook/States'
import { Composer } from '../Composer/Composer'
import { Pickers, PlacePick, type PlacePickProps } from './PlacePick'

const LONG = [...PROJECT_LIST, { id: 'long', project: { ...HALYARD, seed: 'long', name: 'Gateway for the partner dashboard’s webhooks' } }]

const meta = {
  title: 'Composer/PlacePick',
  component: PlacePick,
  parameters: { layout: 'padded' },
  // The grid of states lays its cells out itself.
  decorators: [(Story, { parameters }) => (parameters.pseudo ? Story() : <div style={{ width: 600, minHeight: 320 }}>{Story()}</div>)],
  args: { value: null, projects: PROJECT_LIST, computer: 'This Mac', onChange: fn() },
} satisfies Meta<typeof PlacePick>
export default meta
type Story = StoryObj<typeof meta>

/** Where what is asked goes, in the composer's lower row before who answers it: no project, a chat on this Mac. */
function InTheComposer(args: PlacePickProps) {
  const [value, setValue] = useState(args.value)
  const [draft, setDraft] = useState('')
  return (
    <Composer
      value={draft}
      onChange={setDraft}
      onSubmit={() => setDraft('')}
      placeholder="Ask anything"
      picker={
        <Pickers>
          <PlacePick
            {...args}
            value={value}
            onChange={(next) => {
              setValue(next)
              args.onChange(next)
            }}
          />
          <ChatModel />
        </Pickers>
      }
    />
  )
}

export const Default: Story = { render: (args) => <InTheComposer {...args} /> }

/** Open: no project first, with the computer's glyph, then each project by its mark; what a place means shows at the foot as it is highlighted. */
export const Open: Story = {
  render: (args) => <InTheComposer {...args} />,
  play: async ({ canvasElement, args }) => {
    await userEvent.click(within(canvasElement).getByRole('button', { name: 'Where it goes: No project' }))
    const menu = within(document.body)
    await expect(await menu.findByRole('menuitemradio', { name: 'No project' })).toHaveAttribute('aria-checked', 'true')
    await userEvent.click(menu.getByRole('menuitemradio', { name: 'Kestrel' }))
    await expect(args.onChange).toHaveBeenCalledWith('kestrel')
    // The menu goes back into the button before it opens again.
    await waitFor(() => expect(menu.queryByRole('menu')).toBeNull())
    await userEvent.click(within(canvasElement).getByRole('button', { name: 'Where it goes: Kestrel' }))
    await userEvent.hover(await menu.findByRole('menuitemradio', { name: 'No project' }))
    await waitFor(() => expect(menu.getByText('A chat on This Mac', { selector: '[aria-hidden="true"]' })).toBeVisible())
  },
}

/** A project picked: its mark and name. */
export const AProject: Story = { args: { value: 'halyard' }, render: (args) => <InTheComposer {...args} /> }

/** A workspace that isn't the person's own computer: no chat on no project, only the projects. */
export const NotThisComputer: Story = {
  args: { value: 'kestrel', computer: undefined },
  render: (args) => <InTheComposer {...args} />,
  play: async ({ canvasElement }) => {
    await userEvent.click(within(canvasElement).getByRole('button', { name: 'Where it goes: Kestrel' }))
    const menu = within(document.body)
    await expect(await menu.findByRole('menuitemradio', { name: 'Kestrel' })).toBeInTheDocument()
    await expect(menu.queryByRole('menuitemradio', { name: 'No project' })).toBeNull()
  },
}

/** A long name is cut short, so the model's pick keeps its place beside it. */
export const LongName: Story = { args: { value: 'long', projects: LONG }, render: (args) => <InTheComposer {...args} /> }

export const Dark: Story = { ...Open, globals: { theme: 'dark' } }

export const AllStates: Story = {
  parameters: statesParameters,
  render: (args) => (
    <States
      size="wide"
      cells={[
        { state: 'no project', node: <PlacePick {...args} /> },
        { state: 'hover', node: <PlacePick {...args} /> },
        { state: 'focus', node: <PlacePick {...args} /> },
        { state: 'pressed', node: <PlacePick {...args} /> },
        { state: 'a project', node: <PlacePick {...args} value="kestrel" /> },
        { state: 'long name', node: <PlacePick {...args} projects={LONG} value="long" /> },
        { state: 'not this computer', node: <PlacePick {...args} computer={undefined} value="halyard" /> },
        {
          state: 'beside the model',
          node: (
            <Pickers>
              <PlacePick {...args} />
              <ChatModel />
            </Pickers>
          ),
        },
      ]}
    />
  ),
}
