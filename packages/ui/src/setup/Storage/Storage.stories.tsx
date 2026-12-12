import type { Meta, StoryObj } from '@storybook/react-vite'
import { expect, fn, userEvent, within } from 'storybook/test'

import { States, statesOn } from '../../storybook/States'
import { InSettingsPage } from '../SettingParts/inSettingsPage'
import { type StoragePlaceRow, Storage, storageSize } from './Storage'

const MB = 1024 ** 2
const GB = 1024 ** 3

const freeUp = { id: 'worktrees', onFreeUp: fn() }

const places = (figures: Partial<Record<string, StoragePlaceRow['figure']>> = {}): ReadonlyArray<StoragePlaceRow> => [
  {
    id: 'profile',
    title: 'Profile',
    icon: 'person',
    path: '/home/me/.local/share/althar',
    figure: figures.profile ?? { state: 'done', bytes: 184 * MB },
  },
  {
    id: 'logs',
    title: 'Logs',
    icon: 'list',
    path: '/home/me/.local/share/althar/logs',
    figure: figures.logs ?? { state: 'done', bytes: 12.4 * MB },
  },
  {
    id: 'worktrees',
    title: 'Task folders',
    path: '/home/me/Althar',
    figure: figures.worktrees ?? { state: 'done', bytes: 23.6 * GB },
  },
]

const meta = {
  title: 'Setup/Storage',
  component: Storage,
  args: { places: places(), onShow: fn(), onMeasureAgain: fn(), freeUp },
  // On a settings page, as About Althar draws it.
  decorators: [
    (Story) => (
      <InSettingsPage.Provider value>
        <div style={{ width: 640 }}>{Story()}</div>
      </InSettingsPage.Provider>
    ),
  ],
} satisfies Meta<typeof Storage>
export default meta
type Story = StoryObj<typeof meta>

/**
 * A module a place, its path under its name and its share and size at its end, the task folders leading with Free up
 * space; on hover or focus, Copy path and Show over its end, Show's tooltip saying the path.
 */
export const WithSizes: Story = {
  play: async ({ canvasElement, args }) => {
    const view = within(canvasElement)
    await expect(view.getByRole('list', { name: 'Storage' }).children).toHaveLength(3)
    await expect(view.getByText('24 GB')).toBeInTheDocument()
    await expect(view.getByText('99%')).toBeInTheDocument()
    await expect(view.getAllByText('<1%')).toHaveLength(2)
    await expect(view.getByText('/home/me/Althar')).toBeInTheDocument()
    const show = view.getByRole('button', { name: 'Show in Files, Task folders' })
    await expect(show).toHaveAttribute('title', 'Show in Files: /home/me/Althar')
    await userEvent.click(view.getByRole('button', { name: 'Free up space' }))
    await expect(freeUp.onFreeUp).toHaveBeenCalledOnce()
    // What a place can do shows over its end once it has focus, as on hover.
    show.focus()
    await userEvent.click(show)
    await expect(args.onShow).toHaveBeenCalledWith('worktrees')
  },
}

/** Sizes still being worked out: task folders can take a while, and Measure again waits. */
export const Measuring: Story = {
  args: {
    places: places({
      profile: { state: 'measuring' },
      logs: { state: 'done', bytes: 12 * MB },
      worktrees: { state: 'measuring' },
    }),
  },
  play: async ({ canvasElement }) => {
    const view = within(canvasElement)
    await expect(view.getAllByText('measuring…')).toHaveLength(2)
    // No share until every size is in: a part never shows as the whole.
    await expect(view.queryByText(/%$/)).toBeNull()
    await expect(view.getByRole('button', { name: 'Measure again' })).toBeDisabled()
  },
}

/** The walk ran out of time: what it counted so far, said to be a lower bound, and no shares, as the whole isn't known. */
export const Approximate: Story = {
  args: {
    places: places({
      worktrees: { state: 'done', bytes: 41 * GB, approximate: true },
    }),
  },
  play: async ({ canvasElement }) => {
    await expect(within(canvasElement).getByText(/41 GB/)).toHaveTextContent('at least 41 GB')
    await expect(within(canvasElement).queryByText(/%$/)).toBeNull()
  },
}

/** Some entries couldn't be read: the size is a lower bound, and the count of what was left out shows flat under the module. */
export const Unreadable: Story = {
  args: {
    places: places({
      worktrees: { state: 'done', bytes: 12 * GB, unreadable: 3 },
    }),
  },
  play: async ({ canvasElement }) => {
    const view = within(canvasElement)
    await expect(view.getByText(/12 GB/)).toHaveTextContent('at least 12 GB')
    await expect(view.getByText('3 items couldn’t be read')).toBeInTheDocument()
    await expect(view.queryByText(/%$/)).toBeNull()
  },
}

/** A folder that isn't there yet, such as task folders before the first task: no size, nothing to show, and nothing to free. */
export const MissingFolder: Story = {
  args: {
    places: places({
      worktrees: { state: 'missing' },
      logs: { state: 'failed' },
    }),
  },
  play: async ({ canvasElement }) => {
    const view = within(canvasElement)
    await expect(view.getByText('not there yet')).toBeInTheDocument()
    await expect(view.getByText('couldn’t be measured')).toBeInTheDocument()
    await expect(
      view.getByRole('button', {
        name: 'Show in Files, Task folders',
      }),
    ).toBeDisabled()
    await expect(view.queryByRole('button', { name: 'Free up space' })).toBeNull()
  },
}

/** Measure again takes the figures anew. */
export const MeasureAgain: Story = {
  play: async ({ canvasElement, args }) => {
    await userEvent.click(within(canvasElement).getByRole('button', { name: 'Measure again' }))
    await expect(args.onMeasureAgain).toHaveBeenCalledOnce()
  },
}

export const Sizes: Story = {
  render: () => <p>{[0, 900, 5 * 1024, 640 * MB, 2.3 * GB, 14 * GB].map(storageSize).join(' · ')}</p>,
  play: async ({ canvasElement }) => {
    await expect(within(canvasElement).getByText('0 B · 900 B · 5 KB · 640 MB · 2.3 GB · 14 GB')).toBeInTheDocument()
  },
}

/** Show failed, as where no file manager opens: the module says why, flat under it, its path above to copy. */
export const ShowFailed: Story = {
  args: {
    places: places().map((place) => (place.id === 'logs' ? { ...place, problem: 'No application is registered to open folders' } : place)),
  },
  play: async ({ canvasElement }) => {
    await expect(within(canvasElement).getByRole('alert')).toHaveTextContent(
      'Couldn’t open it: No application is registered to open folders',
    )
    await expect(within(canvasElement).getByText('/home/me/.local/share/althar/logs')).toBeVisible()
  },
}

/** Copy path, from the keyboard: the whole path goes on the clipboard, and the button says it copied. */
export const CopyPath: Story = {
  args: { copy: fn(async () => undefined) },
  play: async ({ canvasElement, args }) => {
    const view = within(canvasElement)
    const button = view.getByRole('button', { name: 'Copy path, Profile' })
    button.focus()
    await userEvent.keyboard('{Enter}')
    await expect(args.copy).toHaveBeenCalledWith('/home/me/.local/share/althar')
    await expect(await view.findByRole('button', { name: 'Copied' })).toHaveFocus()
  },
}

/** Copy path where the clipboard refuses, as in a window not allowed to write it: the path, focused and selected, to copy by hand. */
export const CopyRefused: Story = {
  args: { copy: fn(async () => Promise.reject(new Error('Write permission denied.'))) },
  play: async ({ canvasElement }) => {
    const view = within(canvasElement)
    view.getByRole('button', { name: 'Copy path, Profile' }).focus()
    await userEvent.keyboard('{Enter}')
    const field = await view.findByRole('textbox', { name: 'Path, Profile' })
    await expect(field).toHaveValue('/home/me/.local/share/althar')
    await expect(field).toHaveFocus()
    await expect((field as HTMLInputElement).selectionEnd).toBe('/home/me/.local/share/althar'.length)
  },
}

const shown = (figures: Partial<Record<string, StoragePlaceRow['figure']>> = {}, problem?: string) => (
  <Storage
    places={places(figures).map((place) => (problem !== undefined && place.id === 'logs' ? { ...place, problem } : place))}
    onShow={fn()}
    onMeasureAgain={fn()}
    freeUp={freeUp}
  />
)

/** Every state a person meets: sizes in, measuring, a lower bound, missing and failed, Show failed, and a module under the pointer. */
export const AllStates: Story = {
  parameters: statesOn({ hover: 'li:last-child', focus: 'li:last-child', pressed: 'li:last-child' }),
  render: () => (
    <States
      size="wide"
      cells={[
        { state: 'sizes in', node: shown() },
        { state: 'measuring', node: shown({ profile: { state: 'measuring' }, worktrees: { state: 'measuring' } }) },
        { state: 'a lower bound', node: shown({ worktrees: { state: 'done', bytes: 12 * GB, unreadable: 3 } }) },
        { state: 'missing, failed', node: shown({ worktrees: { state: 'missing' }, logs: { state: 'failed' } }) },
        { state: 'show failed', node: shown({}, 'No application is registered to open folders') },
        { state: 'hover', node: shown() },
      ]}
    />
  ),
}
