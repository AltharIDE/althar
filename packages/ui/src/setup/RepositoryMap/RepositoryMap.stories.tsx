import type { Meta, StoryObj } from '@storybook/react-vite'
import { expect, fn, userEvent, within } from 'storybook/test'

import { MAP_HALYARD, MAP_HOSTS, MAP_KESTREL } from '../../fixtures/setup/setup'
import { device } from '../../foundations/device'
import { Brand } from '../../foundations/brands/brands'
import { HostReach } from '../../foundations/vocabulary'
import { States, statesOn } from '../../storybook/States'
import { RepositoryMap } from './RepositoryMap'

const meta = {
  title: 'Setup/RepositoryMap',
  component: RepositoryMap,
  parameters: { layout: 'padded' },
  // On a settings page's canvas, at the width its sections take.
  decorators: [(Story) => <div style={{ maxWidth: 760, background: 'var(--n-2)', padding: '8px 0' }}>{Story()}</div>],
  args: { repositories: MAP_KESTREL, hosts: MAP_HOSTS, onOpen: fn(), onConnect: fn() },
} satisfies Meta<typeof RepositoryMap>
export default meta
type Story = StoryObj<typeof meta>

/** Three folders: two fanning into GitHub, which Althar is connected to, and one into GitLab, which it isn't, its wire dashed. */
export const Kestrel: Story = {
  play: async ({ args, canvasElement }) => {
    const map = within(canvasElement)
    await expect(within(map.getByRole('list', { name: `On ${device.this}` })).getAllByRole('listitem')).toHaveLength(3)
    await expect(map.getByRole('region', { name: 'GitHub' })).toHaveTextContent('Connected as balazs')
    await expect(map.getByRole('region', { name: 'GitLab' })).toHaveTextContent('Not connected')
    // Each card says where its work goes, as the wires draw it.
    await expect(map.getByText('Its work goes to kestrel-ops/infra on GitLab.')).toBeInTheDocument()
    await expect(canvasElement.querySelectorAll('svg g')).toHaveLength(3)
    // A card opens the repository's own page.
    await userEvent.click(map.getByRole('button', { name: /^kestrel-api/ }))
    await expect(args.onOpen).toHaveBeenCalledWith('api')
  },
}

/** A fork: one wire to its host, and said in full where its pushes and its pull requests go. */
export const Fork: Story = {
  args: { repositories: MAP_HALYARD },
  play: async ({ canvasElement }) => {
    await expect(
      within(canvasElement).getByText('It pushes to balazs/halyard-api on GitHub, and its pull requests open on halyard/api.'),
    ).toBeInTheDocument()
  },
}

/** GitHub's sign-in stopped working: in violet, with the way to sign in again on its card. */
export const SignInAgain: Story = {
  args: { hosts: MAP_HOSTS.map((host) => (host.id === 'github' ? { ...host, reach: HostReach.SignInAgain } : host)) },
  play: async ({ args, canvasElement }) => {
    const map = within(canvasElement)
    await expect(map.getByRole('region', { name: 'GitHub' })).toHaveTextContent('Its sign-in stopped working')
    await userEvent.click(map.getByRole('button', { name: 'Sign in to GitHub again' }))
    await expect(args.onConnect).toHaveBeenCalledWith('github')
    await userEvent.click(map.getByRole('button', { name: 'Connect GitLab' }))
    await expect(args.onConnect).toHaveBeenLastCalledWith('gitlab')
  },
}

/** One whose work stays on this computer: last, with no wire. */
export const StaysHere: Story = {
  args: { repositories: [...MAP_KESTREL.slice(0, 1), { id: 'notes', name: 'kestrel-notes', where: '~/code/kestrel-notes' }] },
  play: async ({ canvasElement }) => {
    await expect(within(canvasElement).getByText(`Its work stays on ${device.this}.`)).toBeInTheDocument()
    await expect(canvasElement.querySelectorAll('svg g')).toHaveLength(1)
  },
}

/** Nothing goes anywhere yet: the folders alone, across, with no hosts and no wires. */
export const NowhereYet: Story = {
  args: { repositories: [{ id: 'notes', name: 'kestrel-notes', where: '~/code/kestrel-notes' }], hosts: [] },
  play: async ({ canvasElement }) => {
    await expect(canvasElement.querySelectorAll('svg g')).toHaveLength(0)
  },
}

/** One that isn't on this computer, on a company's own GitLab. */
export const Elsewhere: Story = {
  args: {
    repositories: [{ id: 'infra', name: 'kestrel-infra', remote: { host: 'gitlab', path: 'kestrel-ops/infra' } }],
    hosts: [{ id: 'gitlab', name: 'GitLab', brand: Brand.GitLab, instance: 'git.kestrel.dev', reach: HostReach.Connected }],
  },
  play: async ({ canvasElement }) => {
    const map = within(canvasElement)
    await expect(map.getByText(`Not on ${device.this}`)).toBeVisible()
    await expect(map.getByRole('region', { name: 'GitLab' })).toHaveTextContent('git.kestrel.dev')
  },
}

/** A host Althar doesn't connect to: by its address, with a globe for a mark, and nothing to press. */
export const UnknownHost: Story = {
  args: {
    repositories: [{ id: 'ops', name: 'ops', where: '~/code/ops', remote: { host: 'git.northwind.io', path: 'ops/infra' } }],
    hosts: [{ id: 'git.northwind.io', name: 'git.northwind.io', reach: HostReach.Unknown }],
  },
  play: async ({ canvasElement }) => {
    const host = within(within(canvasElement).getByRole('region', { name: 'git.northwind.io' }))
    await expect(host.getByText('Not a host Althar connects to')).toBeVisible()
    await expect(host.queryByRole('button')).toBeNull()
  },
}

/** Each folder on a host of its own: the hosts keep apart, none over the one above. */
export const ManyHosts: Story = {
  args: {
    repositories: [
      { id: 'app', name: 'kestrel-app', where: '~/code/kestrel-app', remote: { host: 'github', path: 'kestrel/app' } },
      { id: 'infra', name: 'kestrel-infra', where: '~/code/kestrel-infra', remote: { host: 'gitlab', path: 'kestrel-ops/infra' } },
      { id: 'site', name: 'kestrel-site', where: '~/code/kestrel-site', remote: { host: 'bitbucket', path: 'kestrel/site' } },
    ],
    hosts: [...MAP_HOSTS, { id: 'bitbucket', name: 'Bitbucket', brand: Brand.Bitbucket, reach: HostReach.Connected, account: 'balazs' }],
  },
  play: async ({ canvasElement }) => {
    const tops = [...canvasElement.querySelectorAll<HTMLElement>('section')].map((host) => Number.parseFloat(host.style.top))
    for (const [at, top] of tops.entries()) if (at > 0) await expect(top - (tops[at - 1] ?? 0)).toBeGreaterThanOrEqual(64 + 8)
  },
}

/** A folder picked, being read: it waits at the foot, until its repositories are known. */
export const Reading: Story = {
  args: { repositories: MAP_KESTREL.slice(0, 2), reading: [{ id: 'reading', name: 'kestrel-infra', where: '~/code/kestrel-infra' }] },
  play: async ({ canvasElement }) => {
    await expect(within(canvasElement).getByText('Reading…')).toBeVisible()
  },
}

/** Long names and deep folders: cut short, the cards keeping their height. */
export const Long: Story = {
  args: {
    repositories: [
      {
        id: 'payments',
        name: 'northwind-payments-service-reconciliation-worker',
        where: '~/Projects/northwind/platform/services/payments-service',
        remote: { host: 'github', path: 'northwind-platform/payments-service-reconciliation-worker' },
      },
    ],
  },
}

/** Without the consumer's ways to open or connect, the cards are only said, and no host offers anything. */
export const ReadOnly: Story = {
  args: { onOpen: undefined, onConnect: undefined },
  play: async ({ canvasElement }) => {
    const map = within(canvasElement)
    await expect(map.queryByRole('button')).toBeNull()
  },
}

/** In the dark. */
export const Dark: Story = { globals: { theme: 'dark' } }

/** A card at rest, pointed at (its wire lit), focused and pressed, and the map in each of its kinds. */
export const AllStates: Story = {
  parameters: statesOn({ hover: 'li:first-child button', focus: 'li:first-child button', pressed: 'li:first-child button' }),
  render: (args) => (
    // A whole map to a cell: a half-width cell is narrower than any page it is set on.
    <States
      size="thread"
      cells={[
        { state: 'rest', node: <RepositoryMap {...args} /> },
        { state: 'hover', node: <RepositoryMap {...args} /> },
        { state: 'focus', node: <RepositoryMap {...args} /> },
        { state: 'pressed', node: <RepositoryMap {...args} /> },
        { state: 'fork', node: <RepositoryMap {...args} {...Fork.args} /> },
        { state: 'sign in again', node: <RepositoryMap {...args} {...SignInAgain.args} /> },
        { state: 'stays here', node: <RepositoryMap {...args} {...StaysHere.args} /> },
        { state: 'nowhere yet', node: <RepositoryMap {...args} {...NowhereYet.args} /> },
        { state: 'elsewhere', node: <RepositoryMap {...args} {...Elsewhere.args} /> },
        { state: 'unknown host', node: <RepositoryMap {...args} {...UnknownHost.args} /> },
        { state: 'many hosts', node: <RepositoryMap {...args} {...ManyHosts.args} /> },
        { state: 'reading', node: <RepositoryMap {...args} {...Reading.args} /> },
        { state: 'long', node: <RepositoryMap {...args} {...Long.args} /> },
        { state: 'dark', dark: true, node: <RepositoryMap {...args} /> },
      ]}
    />
  ),
}
