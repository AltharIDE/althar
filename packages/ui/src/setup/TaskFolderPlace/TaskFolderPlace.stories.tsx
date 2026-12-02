import type { Meta, StoryObj } from '@storybook/react-vite'
import { expect, fn, userEvent, within } from 'storybook/test'

import { SettingList } from '../Preferences/Preferences'
import { TaskFolderPlace, type TaskFolderPlaceProps } from './TaskFolderPlace'

const GB = 1024 ** 3

/** Moved to an external disk, eleven tasks' folders still in the default place. */
const MOVED: TaskFolderPlaceProps = {
  crumbs: ['Studio SSD', 'Althar'],
  path: '/Volumes/Studio SSD/Althar',
  defaultPath: '~/Althar',
  inUse: '/Volumes/Studio SSD/Althar',
  from: 'setting',
  problem: null,
  free: 612 * GB,
  earlier: [{ folder: '~/Althar', count: 11 }],
  onChoose: fn(),
  onDefault: fn(),
  onShow: fn(),
}

const meta = {
  title: 'Setup/TaskFolderPlace',
  component: TaskFolderPlace,
  parameters: { layout: 'centered' },
  decorators: [
    (Story) => (
      <div style={{ width: 680 }}>
        <SettingList>{Story()}</SettingList>
      </div>
    ),
  ],
  args: MOVED,
} satisfies Meta<typeof TaskFolderPlace>
export default meta
type Story = StoryObj<typeof meta>

/** Where the platform keeps them, as most people have it. */
export const Default: Story = {
  args: { crumbs: ['Home', 'Althar'], path: '~/Althar', inUse: '~/Althar', from: 'default', free: 31 * GB, earlier: [] },
}

export const Moved: Story = {}

export const MovedDark: Story = { globals: { theme: 'dark' } }

/** The menu: the folder chosen and the default, another folder, and the folder in the file manager. */
export const MenuOpen: Story = {
  play: async ({ canvasElement }) => {
    await userEvent.click(within(canvasElement).getByRole('button', { name: /Task folders/ }))
    const body = within(canvasElement.ownerDocument.body)
    await expect(await body.findByRole('menuitemradio', { name: /Studio SSD/ })).toBeVisible()
    await expect(body.getByRole('menuitem', { name: /Choose another folder/ })).toBeVisible()
  },
}

/** The drive isn't connected: new tasks go to the default meanwhile, and the menu leads with that. */
export const Missing: Story = {
  args: { problem: 'missing', inUse: '~/Althar', free: null },
  play: async ({ canvasElement, args }) => {
    await userEvent.click(within(canvasElement).getByRole('button', { name: /Task folders/ }))
    await userEvent.click(await within(canvasElement.ownerDocument.body).findByRole('menuitem', { name: 'Use ~/Althar instead' }))
    await expect(args.onDefault).toHaveBeenCalled()
  },
}

/** Its disk is nearly full. */
export const Low: Story = { args: { free: 1.2 * GB, earlier: [] } }

/** On Windows, on another drive. */
export const OtherDrive: Story = {
  args: { crumbs: ['D:', 'Althar'], path: 'D:\\Althar', defaultPath: 'C:\\Users\\sam\\Althar', inUse: 'D:\\Althar', earlier: [] },
}

/** Set by ALTHAR_WORKTREES where Althar starts: said, not changed here. */
export const SetOutside: Story = {
  args: { crumbs: ['srv', 'althar-tasks'], path: '/srv/althar-tasks', inUse: '/srv/althar-tasks', from: 'environment', earlier: [] },
}

/** A pick Althar won't use, said in red under the row. */
export const Refused: Story = { args: { error: 'That folder is in a git repository. Choose one outside it.' } }
