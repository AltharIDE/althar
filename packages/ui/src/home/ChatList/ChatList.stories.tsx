import type { Meta, StoryObj } from '@storybook/react-vite'
import { useState } from 'react'
import { expect, fn, userEvent, within } from 'storybook/test'

import { CHATS, CHATS_ARCHIVED } from '../../fixtures/home/chats'
import { PROJECT_LIST } from '../../fixtures/home/home'
import { type StateCell, States } from '../../storybook/States'
import { ProjectList } from '../ProjectList/ProjectList'
import { type ChatListItem, ChatList } from './ChatList'

const meta = {
  title: 'Home/ChatList',
  component: ChatList,
  parameters: { layout: 'padded' },
  // The grid of states lays its cells out itself.
  decorators: [(Story, { parameters }) => (parameters.pseudo ? Story() : <div style={{ width: 296 }}>{Story()}</div>)],
  args: {
    chats: CHATS,
    archived: CHATS_ARCHIVED,
    onOpen: fn(),
    onNew: fn(),
    onPin: fn(),
    onArchive: fn(),
  },
} satisfies Meta<typeof ChatList>
export default meta
type Story = StoryObj<typeof meta>

/** The chats on this Mac: pinned first, then the latest; a still dot where an agent is at it, violet where one waits on you. */
export const Default: Story = {}

/** The chat shown in the middle is the chosen row. */
export const OneOpen: Story = { args: { open: 'c-slow' } }

/** Hovered or focused, a row offers Pin and Archive over its end. */
export const Actions: Story = {
  play: async ({ canvasElement, args }) => {
    const canvas = within(canvasElement)
    const [unpin] = canvas.getAllByRole('button', { name: 'Unpin' })
    if (unpin) await userEvent.click(unpin)
    await expect(args.onPin).toHaveBeenCalledWith('c-ports', false)
    await userEvent.click(canvas.getAllByRole('button', { name: 'Archive' })[1] as HTMLElement)
    await expect(args.onArchive).toHaveBeenCalledWith('c-space')
  },
}

/** The archived fold opens to the chats put away; opening one opens it, and none has Pin or Archive. */
export const ArchivedOpen: Story = {
  play: async ({ canvasElement, args }) => {
    const canvas = within(canvasElement)
    await userEvent.click(canvas.getByRole('button', { name: /^Archived/ }))
    await userEvent.click(canvas.getByRole('button', { name: /^Plan a weekend in Lisbon/ }))
    await expect(args.onOpen).toHaveBeenCalledWith('c-lisbon')
  },
}

/** Nothing put away: no fold. */
export const NoneArchived: Story = { args: { archived: [] } }

/** No chat yet: what will be here, and how it gets here. */
export const Empty: Story = { args: { chats: [], archived: [] } }

/** Only chats put away: the fold, and nothing over it. */
export const OnlyArchived: Story = { args: { chats: [] } }

/** Pin and Archive move the rows: pinned first, then the latest, as the window sorts them. */
function Living(args: Parameters<typeof ChatList>[0]) {
  const [chats, setChats] = useState<readonly ChatListItem[]>(CHATS)
  const [archived, setArchived] = useState<readonly ChatListItem[]>(CHATS_ARCHIVED)
  const sorted = [...chats.filter((one) => one.pinned === true), ...chats.filter((one) => one.pinned !== true)]
  return (
    <ChatList
      {...args}
      chats={sorted}
      archived={archived}
      onPin={(id, pinned) => setChats((now) => now.map((one) => (one.id === id ? { ...one, pinned } : one)))}
      onArchive={(id) => {
        const gone = chats.find((one) => one.id === id)
        setChats((now) => now.filter((one) => one.id !== id))
        if (gone) setArchived((now) => [{ ...gone, pinned: false }, ...now])
      }}
    />
  )
}
export const PinAndArchive: Story = { render: (args) => <Living {...args} /> }

/** Under the projects, as the home's side has it: the same heading, glyph column and edges. */
export const UnderTheProjects: Story = {
  decorators: [(Story) => <div style={{ width: 296, display: 'flex', flexDirection: 'column', gap: 8 }}>{Story()}</div>],
  render: (args) => (
    <>
      <ProjectList
        projects={PROJECT_LIST.map((p) => ({ id: p.id, project: p.project, yours: p.yours, tasks: [] }))}
        onOpenProject={fn()}
        onNewProject={fn()}
      />
      <ChatList {...args} open="c-space" />
    </>
  ),
}

export const Dark: Story = { ...UnderTheProjects, globals: { theme: 'dark' } }

/** Each at the side's width, as the home draws it. */
const atTheSide = (cells: StateCell[]) => cells.map((c) => ({ ...c, node: <div style={{ width: 296 }}>{c.node}</div> }))

export const AllStates: Story = {
  // A row hovered, and one focused from the keyboard: each shows Pin and Archive over its end.
  parameters: {
    pseudo: {
      hover: ["[data-force='hover'] li:nth-child(2)"],
      focusVisible: ["[data-force='focus'] li:nth-child(2) > button"],
      focusWithin: ["[data-force='focus'] li:nth-child(2)"],
    },
  },
  render: (args) => (
    <States
      size="wide"
      cells={atTheSide([
        { state: 'chats', node: <ChatList {...args} /> },
        { state: 'one open', node: <ChatList {...args} open="c-slow" /> },
        { state: 'hover', node: <ChatList {...args} /> },
        { state: 'focus', node: <ChatList {...args} /> },
        { state: 'no actions', node: <ChatList {...args} onPin={undefined} onArchive={undefined} /> },
        { state: 'only archived', node: <ChatList {...args} chats={[]} /> },
        { state: 'empty', node: <ChatList {...args} chats={[]} archived={[]} /> },
      ])}
    />
  ),
}
