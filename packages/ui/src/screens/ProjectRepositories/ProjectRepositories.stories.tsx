import type { Meta, StoryObj } from '@storybook/react-vite'
import { useState } from 'react'
import { expect, fireEvent, fn, userEvent, within } from 'storybook/test'

import { device } from '../../foundations/device'
import { CLONE_HOSTS, CLONE_REPOSITORIES, MAP_HALYARD, MAP_HOSTS, MAP_MERIDIAN } from '../../fixtures/setup/setup'
import { RepositoryClone } from '../../setup/RepositoryClone/RepositoryClone'
import type { MapRepository, ReadingFolder } from '../../setup/RepositoryMap/RepositoryMap'
import { States } from '../../storybook/States'
import { ProjectRepositories } from './ProjectRepositories'

const meta = {
  title: 'Screens/ProjectRepositories',
  component: ProjectRepositories,
  parameters: { layout: 'fullscreen' },
  // On a section's sheet, at the width a project's settings give it.
  decorators: [
    (Story) => (
      <div style={{ background: 'var(--n-2)', padding: '24px 48px 72px', minHeight: '100vh' }}>
        <div style={{ maxWidth: 980, padding: '18px 22px', borderRadius: 12, background: 'var(--n-1)' }}>{Story()}</div>
      </div>
    ),
  ],
  args: {
    project: 'Meridian',
    repositories: MAP_MERIDIAN,
    hosts: MAP_HOSTS,
    worktrees: '~/Althar/meridian',
    onTowardChange: fn(),
    onTowardCreate: fn(),
    onTargetChange: fn(),
    onLeaveOut: fn(),
    onOpen: fn(),
    onConnect: fn(),
    onAdd: fn(),
    onDrop: fn(),
    onClone: fn(),
  },
} satisfies Meta<typeof ProjectRepositories>
export default meta
type Story = StoryObj<typeof meta>

/** The repositories themselves, which take the drops. */
const regionOf = (canvasElement: HTMLElement) => within(canvasElement).getByRole('region', { name: 'Repositories' })

/** Meridian's three: where each is on this computer, and where its work goes. */
export const Default: Story = {
  play: async ({ canvasElement }) => {
    const page = within(canvasElement)
    await expect(page.getByRole('heading', { level: 2, name: 'Repositories' })).toBeVisible()
    // The map says what it is: no line under the title, its columns named in plain words.
    await expect(page.getByRole('heading', { level: 3, name: `On ${device.this}` })).toBeVisible()
  },
}

/** Halyard's one, a fork. */
export const OneFork: Story = { args: { project: 'Halyard', repositories: MAP_HALYARD, worktrees: '~/Althar/halyard' } }

/** A folder picked, being read: the button says it is busy, and the folder waits on the left. */
export const Adding: Story = {
  args: {
    repositories: MAP_MERIDIAN.slice(0, 2),
    reading: [{ id: 'reading', name: 'meridian-infra', where: '~/code/meridian-infra' }],
    adding: true,
  },
}

/** Cloning one it doesn't have yet: chosen from your repositories on GitHub, or a URL pasted, over the map. */
export const Cloning: Story = {
  args: {
    cloning: (
      <RepositoryClone
        hosts={CLONE_HOSTS}
        repositories={CLONE_REPOSITORIES}
        query=""
        onQuery={fn()}
        chosen="gh:meridian/web"
        onChoose={fn()}
        onConnect={fn()}
        where="~/code"
        onWhere={fn()}
        onClone={fn()}
        onCancel={fn()}
      />
    ),
  },
  play: async ({ canvasElement }) => {
    const page = within(canvasElement)
    await expect(page.getByRole('region', { name: 'Clone a repository' })).toBeVisible()
    await expect(page.getByRole('button', { name: 'Clone a repository' })).toHaveAttribute('aria-expanded', 'true')
  },
}

/* More than the list's height holds, so it scrolls. */
const LONG = [
  ...CLONE_REPOSITORIES,
  ...CLONE_REPOSITORIES.map((one) => ({ ...one, id: `${one.id}-docs`, name: `${one.name}-docs`, like: false, here: null })),
]

/* GitLab connected too, and its list not read. */
const failing = (repositories: typeof CLONE_REPOSITORIES) => (
  <RepositoryClone
    hosts={CLONE_HOSTS.map((host) => (host.id === 'gitlab' ? { ...host, connected: true } : host))}
    repositories={repositories}
    failed={['gitlab']}
    onRetry={fn()}
    query=""
    onQuery={fn()}
    chosen="gh:meridian/web"
    onChoose={fn()}
    onConnect={fn()}
    where="~/code"
    onWhere={fn()}
    onClone={fn()}
    onCancel={fn()}
  />
)

/** One host's repositories couldn't be read: said beside Cancel and Clone, with Try again. */
export const CloningFailed: Story = {
  args: { cloning: failing(LONG) },
  play: async ({ canvasElement }) => {
    const panel = within(within(canvasElement).getByRole('region', { name: 'Clone a repository' }))
    await expect(panel.getByRole('alert')).toHaveTextContent('GitLab’s repositories couldn’t be read. Try again')
  },
}

/** The same with a short list: the list keeps its height. */
export const CloningFailedShort: Story = { args: { cloning: failing(CLONE_REPOSITORIES.slice(0, 2)) } }

/** A short list, every one read. */
export const CloningShort: Story = {
  args: {
    cloning: (
      <RepositoryClone
        hosts={CLONE_HOSTS}
        repositories={CLONE_REPOSITORIES.slice(0, 2)}
        query=""
        onQuery={fn()}
        chosen="gh:meridian/web"
        onChoose={fn()}
        onConnect={fn()}
        where="~/code"
        onWhere={fn()}
        onClone={fn()}
        onCancel={fn()}
      />
    ),
  },
}

/** All of it, to try: Clone a repository opens the panel, a row chosen says where it lands, Clone folds it away and the clone settles onto the map, then joins. */
function Live(args: Parameters<typeof ProjectRepositories>[0]) {
  const [open, setOpen] = useState(false)
  const [query, setQuery] = useState('')
  const [chosen, setChosen] = useState<string | null>(null)
  const [where, setWhere] = useState('~/code')
  const [repositories, setRepositories] = useState<readonly MapRepository[]>(MAP_MERIDIAN.slice(0, 2))
  const [reading, setReading] = useState<readonly ReadingFolder[]>([])
  const offered = CLONE_REPOSITORIES.filter((one) => !repositories.some((have) => have.remote?.path === `${one.owner}/${one.name}`))
  const put = () => {
    setOpen(false)
    setQuery('')
    setChosen(null)
  }
  const clone = () => {
    const one = offered.find((each) => each.id === chosen)
    if (one === undefined) return
    const at = one.here ?? `${where}/${one.name}`
    put()
    setReading([{ id: `clone:${one.id}`, name: one.name, where: at }])
    window.setTimeout(() => {
      setReading([])
      setRepositories((now) => [
        ...now,
        {
          id: one.id,
          name: one.name,
          where: at,
          branch: 'main',
          toward: { branch: 'main', defaultBranch: 'main', branches: ['main'] },
          tasks: 0,
          remote: { host: 'github', path: `${one.owner}/${one.name}` },
        },
      ])
    }, 2200)
  }
  return (
    <ProjectRepositories
      {...args}
      repositories={repositories}
      reading={reading}
      onClone={() => (open ? put() : setOpen(true))}
      cloning={
        open ? (
          <RepositoryClone
            hosts={CLONE_HOSTS}
            repositories={offered}
            query={query}
            onQuery={setQuery}
            chosen={chosen}
            onChoose={setChosen}
            onConnect={fn()}
            where={where}
            onWhere={() => setWhere((now) => (now === '~/code' ? '~/Projects' : '~/code'))}
            onClone={clone}
            onCancel={put}
          />
        ) : null
      }
    />
  )
}

/** Choosing one to clone, in the dark. */
export const CloningDark: Story = { ...Cloning, globals: { theme: 'dark' } }

export const Try: Story = { render: (args) => <Live {...args} /> }

/** Cloned: being cloned, it waits on the left as a folder being read does, until it joins them. */
export const ClonedJoining: Story = {
  args: {
    reading: [{ id: 'reading', name: 'meridian-web', where: '~/code/meridian-web' }],
    adding: true,
  },
}

export const StartingAClone: Story = {
  play: async ({ args, canvasElement }) => {
    await userEvent.click(within(canvasElement).getByRole('button', { name: 'Clone a repository' }))
    await expect(args.onClone).toHaveBeenCalledOnce()
  },
}

export const PickingAFolder: Story = {
  play: async ({ args, canvasElement }) => {
    await userEvent.click(within(canvasElement).getByRole('button', { name: 'Add a folder' }))
    await expect(args.onAdd).toHaveBeenCalledOnce()
  },
}

/** A folder held over them says to let go, and dropped, adds it. */
export const DroppingAFolder: Story = {
  play: async ({ args, canvasElement }) => {
    const page = within(canvasElement)
    const root = regionOf(canvasElement)
    const folder = new File([], 'meridian-infra')
    const dataTransfer = { types: ['Files'], files: [folder] }
    await fireEvent.dragEnter(root, { dataTransfer })
    await expect(page.getByText('Let go to add it')).toBeVisible()
    await fireEvent.dragOver(root, { dataTransfer })
    await fireEvent.drop(root, { dataTransfer })
    await expect(args.onDrop).toHaveBeenCalledWith([folder])
    await expect(page.getByText('or drop a folder here')).toBeVisible()
  },
}

/** Something else held over them, like text, isn't a folder, and a folder taken away again is let go. */
export const DraggingSomethingElse: Story = {
  play: async ({ args, canvasElement }) => {
    const page = within(canvasElement)
    const root = regionOf(canvasElement)
    await fireEvent.dragEnter(root, { dataTransfer: { types: ['text/plain'], files: [] } })
    await expect(page.getByText('or drop a folder here')).toBeVisible()
    await fireEvent.dragEnter(root, { dataTransfer: { types: ['Files'], files: [] } })
    await fireEvent.dragLeave(root, { dataTransfer: { types: ['Files'], files: [] } })
    await expect(page.getByText('or drop a folder here')).toBeVisible()
    await fireEvent.drop(root, { dataTransfer: { types: ['Files'], files: [] } })
    await expect(args.onDrop).not.toHaveBeenCalled()
  },
}

/** Without a folder picker, nothing is added here, and nothing says to drop one. */
export const NoAdding: Story = {
  args: { onAdd: undefined, onDrop: undefined, onClone: undefined },
  play: async ({ canvasElement }) => {
    await expect(within(canvasElement).queryByRole('button', { name: 'Add a folder' })).toBeNull()
  },
}

/** None: what will be here and how one gets here, in the map's place, under Add a folder. */
export const NoneYet: Story = {
  args: { repositories: [], worktrees: undefined },
  play: async ({ canvasElement }) => {
    const page = within(canvasElement)
    await expect(page.getByRole('heading', { level: 3, name: 'No repositories yet' })).toBeVisible()
    await expect(page.queryByRole('heading', { name: `On ${device.this}` })).toBeNull()
    await expect(page.getByRole('button', { name: 'Add a folder' })).toBeVisible()
  },
}

/** The same at night. */
export const NoneYetDark: Story = { ...NoneYet, globals: { theme: 'dark' } }

/** The last change didn't happen, and says why. */
export const Failed: Story = { args: { error: 'There’s no git repository in Downloads.' } }

/** At the narrowest a project's settings give it. */
export const Narrow: Story = {
  decorators: [(Story) => <div style={{ width: 640 }}>{Story()}</div>],
}

/** Each at the narrowest a project's settings give it, so the map's two sides and its wires show. */
export const AllStates: Story = {
  render: (args) => (
    <States
      size="thread"
      cells={[
        { state: 'three repositories', node: <ProjectRepositories {...args} /> },
        { state: 'one, a fork', node: <ProjectRepositories {...args} {...OneFork.args} /> },
        { state: 'adding', node: <ProjectRepositories {...args} {...Adding.args} /> },
        { state: 'failed', node: <ProjectRepositories {...args} {...Failed.args} /> },
        { state: 'no adding', node: <ProjectRepositories {...args} {...NoAdding.args} /> },
        { state: 'none yet', node: <ProjectRepositories {...args} {...NoneYet.args} /> },
      ]}
    />
  ),
}
