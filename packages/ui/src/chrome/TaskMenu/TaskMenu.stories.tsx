import type { Meta, StoryObj } from '@storybook/react-vite'
import { expect, fn, userEvent, within } from 'storybook/test'

import { States, statesParameters } from '../../storybook/States'
import { TaskMenu } from './TaskMenu'

/** The menu as each kind of task has it: the consumer gives only what applies where the task stands. */
const working = { onOpen: fn(), editor: 'Cursor', onStop: fn(), onAbandon: fn() }

const meta = {
  title: 'Chrome/TaskMenu',
  component: TaskMenu,
  args: working,
  decorators: [
    (Story, { parameters }) =>
      parameters.pseudo ? (
        Story()
      ) : (
        <div style={{ display: 'flex', justifyContent: 'flex-end', width: 360, minHeight: 300 }}>{Story()}</div>
      ),
  ],
} satisfies Meta<typeof TaskMenu>
export default meta
type Story = StoryObj<typeof meta>

export const Closed: Story = {}
/** While it works, waits on you, or waits out a limit: stop it, or abandon it. */
export const Working: Story = { args: { defaultOpen: true } }
/** Any task can hand its link on: Copy link, which the window says it did at once. */
export const CopyingItsLink: Story = {
  args: { onRename: fn(), onCopyLink: fn(), defaultOpen: true },
  play: async ({ args }) => {
    await userEvent.click(await within(document.body).findByRole('menuitem', { name: 'Copy link' }))
    await expect(args.onCopyLink).toHaveBeenCalledOnce()
  },
}

export const CopyingItsLinkDark: Story = { ...CopyingItsLink, globals: { theme: 'dark' } }
/** A task at work: its team still changes, as a task that hasn't begun does. */
export const ChangingTheTeam: Story = { args: { onChangeTeam: fn(), defaultOpen: true } }

export const ChangingTheTeamDark: Story = { ...ChangingTheTeam, globals: { theme: 'dark' } }

/** A prototype, finished on its branch: made a change in one move, a reviewer on and a pull request to end in. */
export const MakingItAChange: Story = { args: { onChangeTeam: fn(), onMakeChange: fn(), defaultOpen: true } }

export const MakingItAChangeDark: Story = { ...MakingItAChange, globals: { theme: 'dark' } }

/** Stopped by you, its step cut short: resume it, or abandon it. */
export const Stopped: Story = { args: { onStop: undefined, onResume: fn(), defaultOpen: true } }
/** Its plan waits to start, counting down or held: start it now, or abandon it. */
export const Planned: Story = { args: { onOpen: undefined, onStop: undefined, onStartNow: fn(), defaultOpen: true } }
/** Ready, with a draft pull request: mark it ready for review, or abandon it. */
export const DraftReady: Story = { args: { onStop: undefined, onMarkReady: fn(), defaultOpen: true } }
/** Abandoned: reopen it. */
export const Abandoned: Story = { args: { onStop: undefined, onAbandon: undefined, onReopen: fn(), defaultOpen: true } }
/** Merged, it is done for good: only its folder opens. */
export const Merged: Story = { args: { onStop: undefined, onAbandon: undefined, defaultOpen: true } }
/** Merged with commits after its pull request in none yet, it is before you: abandoning leaves them out, and it stays merged. */
export const MergedWithCommitsAfter: Story = { args: { onStop: undefined, merged: true, defaultOpen: true } }
/** With no editor found, nothing but abandoning. */
export const OnlyAbandon: Story = { args: { onOpen: undefined, onStop: undefined, defaultOpen: true } }
/** Long words, as a translation might have them: each row stays one line and ends short with “…”. */
export const LongWords: Story = {
  args: {
    onResume: fn(),
    defaultOpen: true,
    editor: 'Visual Studio Code – Insiders',
    text: {
      stop: 'Stop every agent working on this task at once, wherever each of them is',
    },
  },
}
/** Open, its lead resolves conflicts as its project says, which the choice says too. */
export const Conflicts: Story = { args: { conflicts: { choice: 'project', project: false, onChange: fn() }, defaultOpen: true } }
/** Where it goes otherwise than its project, a dot on the button says so, and its tooltip how. */
export const ConflictsOtherwise: Story = {
  args: { conflicts: { choice: 'on', project: false, onChange: fn() } },
  play: async ({ canvasElement }) => {
    const button = within(canvasElement).getByRole('button', { name: 'More for this task' })
    await expect(button).toHaveAccessibleDescription('Resolve conflicts automatically: on')
  },
}
/** The same choice as its project's, said for the task alone, shows nothing on the button. */
export const ConflictsAsTheProject: Story = {
  args: { conflicts: { choice: 'on', project: true, onChange: fn() } },
  play: async ({ canvasElement }) => {
    await expect(within(canvasElement).getByRole('button', { name: 'More for this task' })).not.toHaveAttribute('aria-describedby')
  },
}
/** Open, everything its agents ask can be allowed with one switch. */
export const AllowEverything: Story = { args: { allowEverything: { on: false, project: false, onChange: fn() }, defaultOpen: true } }
/** Everything on it allowed, with its conflicts dot on the button as before. */
export const AllowedEverything: Story = {
  args: { allowEverything: { on: true, project: false, onChange: fn() }, conflicts: { choice: 'on', project: false, onChange: fn() } },
}
/** Its project allows everything: the task's switch shows on, held, and says where it is turned off. */
export const AllowedByProject: Story = {
  args: { allowEverything: { on: false, project: true, onChange: fn() }, onRules: fn(), defaultOpen: true },
}
/** Working toward a release branch rather than the default (ADR-093): the branch first, its name copied when chosen. */
export const TowardARelease: Story = {
  args: { toward: 'release/0.8.0', defaultOpen: true },
  play: async () => {
    await expect(within(document.body).getByRole('menuitem', { name: 'Into release/0.8.0' })).toBeInTheDocument()
  },
}
export const TowardAReleaseDark: Story = { ...TowardARelease, globals: { theme: 'dark' } }
/** With nothing it can do, there is no menu at all. */
export const NothingToDo: Story = { args: { onOpen: undefined, onStop: undefined, onAbandon: undefined } }

const opened = async (canvasElement: HTMLElement) => {
  await userEvent.click(within(canvasElement).getByRole('button', { name: 'More for this task' }))
  return within(document.body)
}

/** Its folder opens in the editor its files open in, wherever the task stands. */
export const OpeningTheFolder: Story = {
  args: { onStop: undefined, onAbandon: undefined, editor: 'Zed' },
  play: async ({ args, canvasElement }) => {
    const page = await opened(canvasElement)
    await userEvent.click(await page.findByRole('menuitem', { name: /Open in Zed/ }))
    await expect(args.onOpen).toHaveBeenCalledOnce()
  },
}

export const Stopping: Story = {
  play: async ({ args, canvasElement }) => {
    const page = await opened(canvasElement)
    await expect(page.queryByRole('menuitem', { name: /Resume/ })).toBeNull()
    await userEvent.click(await page.findByRole('menuitem', { name: /Stop the task/ }))
    await expect(args.onStop).toHaveBeenCalledOnce()
  },
}

export const Resuming: Story = {
  args: { onStop: undefined, onResume: fn() },
  play: async ({ args, canvasElement }) => {
    const page = await opened(canvasElement)
    await expect(page.queryByRole('menuitem', { name: /Stop the task/ })).toBeNull()
    await userEvent.click(await page.findByRole('menuitem', { name: /Resume/ }))
    await expect(args.onResume).toHaveBeenCalledOnce()
  },
}

export const StartingNow: Story = {
  args: { onStop: undefined, onStartNow: fn() },
  play: async ({ args, canvasElement }) => {
    const page = await opened(canvasElement)
    await userEvent.click(await page.findByRole('menuitem', { name: /Start now/ }))
    await expect(args.onStartNow).toHaveBeenCalledOnce()
  },
}

export const MarkingReady: Story = {
  args: { onStop: undefined, onMarkReady: fn() },
  play: async ({ args, canvasElement }) => {
    const page = await opened(canvasElement)
    await userEvent.click(await page.findByRole('menuitem', { name: /Mark ready for review/ }))
    await expect(args.onMarkReady).toHaveBeenCalledOnce()
  },
}

/** Open, with Attach a pull request… among what it can do. */
export const WithAttach: Story = { args: { onAttach: fn(), defaultOpen: true } }
/** A task that follows the wrong pull request, or none, attaches one: the consumer asks which. */
export const AttachingAPullRequest: Story = {
  args: { onStop: undefined, onAttach: fn() },
  play: async ({ args, canvasElement }) => {
    const page = await opened(canvasElement)
    await userEvent.click(await page.findByRole('menuitem', { name: /Attach a pull request…/ }))
    await expect(args.onAttach).toHaveBeenCalledOnce()
  },
}

const changing = fn()
/** How its conflicts go is three choices side by side, changed in place: the menu stays open to see it. */
export const ChangingConflicts: Story = {
  args: { conflicts: { choice: 'project', project: true, onChange: changing } },
  play: async ({ canvasElement }) => {
    const page = await opened(canvasElement)
    const choices = await page.findByRole('group', { name: 'Resolve conflicts automatically' })
    await expect(within(choices).getByRole('menuitemradio', { name: 'Project (on)' })).toHaveAttribute('aria-checked', 'true')
    await userEvent.click(within(choices).getByRole('menuitemradio', { name: 'Off' }))
    await expect(changing).toHaveBeenCalledWith('off')
    await expect(page.getByRole('menu', { name: 'This task' })).toBeVisible()
  },
}

const allowing = fn()
/** Allowing everything on it is a switch at the row's end, which leaves the menu open. */
export const AllowingEverything: Story = {
  args: { allowEverything: { on: false, project: false, onChange: allowing } },
  play: async ({ canvasElement }) => {
    const page = await opened(canvasElement)
    await userEvent.click(await page.findByRole('menuitemcheckbox', { name: /Allow everything on this task/ }))
    await expect(allowing).toHaveBeenCalledWith(true)
  },
}

const rules = fn()
/** Where its project allows everything, the task's switch is held on, and pressing it opens the project's rules. */
export const OpeningTheRules: Story = {
  args: { allowEverything: { on: false, project: true, onChange: fn() }, onRules: rules },
  play: async ({ canvasElement }) => {
    const page = await opened(canvasElement)
    const held = await page.findByRole('menuitem', { name: /Allow everything on this task/ })
    await expect(held).toHaveTextContent('On for the project, in its Rules')
    await userEvent.click(held)
    await expect(rules).toHaveBeenCalledOnce()
  },
}

/** Every row is one line: what the one highlighted does shows at the menu's foot, and is its description either way. */
export const SayingWhatItDoes: Story = {
  args: { defaultOpen: true, merged: true },
  play: async () => {
    const page = within(document.body)
    const abandon = await page.findByRole('menuitem', { name: /Abandon/ })
    await expect(abandon).toHaveAccessibleDescription('Its pull request stays merged.')
    await userEvent.hover(abandon)
    await expect(await page.findByText('Its pull request stays merged.', { selector: '[aria-hidden="true"]' })).toBeVisible()
  },
}

/** Abandoning is the menu's last item, set apart, grey until it is pointed at, and reached from the keyboard. */
export const Abandoning: Story = {
  play: async ({ args, canvasElement }) => {
    const page = await opened(canvasElement)
    const items = await page.findAllByRole('menuitem')
    await expect(items.at(-1)).toHaveAccessibleName(/Abandon/)
    await userEvent.keyboard('{End}{Enter}')
    await expect(args.onAbandon).toHaveBeenCalledOnce()
  },
}

export const Reopening: Story = {
  args: { onStop: undefined, onAbandon: undefined, onReopen: fn() },
  play: async ({ args, canvasElement }) => {
    const page = await opened(canvasElement)
    await expect(page.queryByRole('menuitem', { name: /Abandon/ })).toBeNull()
    await userEvent.click(await page.findByRole('menuitem', { name: /Reopen/ }))
    await expect(args.onReopen).toHaveBeenCalledOnce()
  },
}

export const AllStates: Story = {
  parameters: statesParameters,
  render: (args) => <States cells={['rest', 'hover', 'focus', 'pressed'].map((state) => ({ state, node: <TaskMenu {...args} /> }))} />,
}

/** Where it runs, among the workspace and its workers: one ready, with what it installs first; one that can't take it, greyed with why. */
export const RunsOn: Story = {
  args: {
    defaultOpen: true,
    runsOn: {
      value: 'workspace',
      places: [
        { value: 'workspace', label: 'This Mac' },
        { value: 'wrk_a', label: 'runner-1', hint: '12 GB free' },
        { value: 'wrk_b', label: 'runner-2', hint: 'Sandbox can’t start', disabled: true },
      ],
      onMove: fn(),
    },
  },
}

export const RunsOnDark: Story = { ...RunsOn, globals: { theme: 'dark' } }
