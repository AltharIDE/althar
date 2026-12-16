import type { Meta, StoryObj } from '@storybook/react-vite'
import { useState } from 'react'
import { expect, fn, userEvent, within } from 'storybook/test'

import { Icon } from '../../foundations/Icon/Icon'
import { Button } from '../../primitives/Button/Button'
import { Code } from '../../primitives/Code/Code'
import { IconButton } from '../../primitives/IconButton/IconButton'
import { SettingGroup, SettingList, SettingRow } from '../Preferences/Preferences'
import { SettingDrill } from '../SettingParts/SettingDrill'
import { SettingItem, SettingItems } from '../SettingParts/SettingItem'
import { SettingsLayout } from '../SettingsLayout/SettingsLayout'
import { SettingsNav } from '../SettingsNav/SettingsNav'
import { type FolderSetup, SetupTimeline } from '../SetupTimeline/SetupTimeline'
import { LONG } from './long'

/*
 * A project's Settings › Running, laid out as the desktop app's RunningSection lays it: what Run starts, dozens of labs
 * and prototypes among them, the first few in sight; each repository's setup, a module that opens in place of the page
 * into a task's folder through its life; then where its tasks' work goes, with the way to change it.
 */

const SHOWN = 6

const REPOSITORIES: ReadonlyArray<{ id: string; name: string; setup: FolderSetup | null }> = [
  {
    id: 'althar',
    name: 'althar',
    setup: {
      by: 'agent',
      copy: ['.env', 'apps/desktop/.env.local'],
      commands: ['bun install --frozen-lockfile', 'bunx playwright install chromium'],
      teardown: ['docker compose down --volumes'],
    },
  },
  { id: 'mobile', name: 'althar-mobile', setup: null },
]

function Page({ onWorksIn, onAdd, onEdit }: { onWorksIn: () => void; onAdd: () => void; onEdit: (id: string) => void }) {
  const [order, setOrder] = useState(LONG)
  const [all, setAll] = useState(false)
  const [setups, setSetups] = useState(REPOSITORIES)
  const [opened, setOpened] = useState<string | null>(null)
  const ids = order.map((one) => one.id)
  const put = (next: readonly string[]) => setOrder(next.flatMap((id) => order.filter((one) => one.id === id)))
  const drilled = setups.find((one) => one.id === opened)
  const keep = (id: string, setup: FolderSetup | null) => setSetups(setups.map((one) => (one.id === id ? { ...one, setup } : one)))
  return (
    <div style={{ minHeight: '100vh' }}>
      <SettingsLayout
        section="running"
        title="Running"
        headingLevel={2}
        side={
          <SettingsNav
            label="Project settings"
            groups={[
              [
                { id: 'general', title: 'General', icon: 'gear' },
                { id: 'code', title: 'Code and issues', icon: 'plug' },
              ],
              [
                { id: 'tasks', title: 'Tasks', icon: 'work' },
                { id: 'rules', title: 'Rules', icon: 'lock' },
                { id: 'running', title: 'Running', icon: 'play' },
              ],
              [{ id: 'notes', title: 'Notes', icon: 'quote' }],
            ]}
            value="running"
            onChange={fn()}
            action={{ title: 'Remove from Althar…', icon: 'close', danger: true, onSelect: fn() }}
          />
        }
      >
        {drilled !== undefined ? (
          <SettingDrill title={drilled.name} back="Running" aside="Setup and teardown" onBack={() => setOpened(null)} headingLevel={3}>
            <SetupTimeline
              setup={drilled.setup}
              onChange={(next) => keep(drilled.id, { ...next, by: 'person' })}
              onClear={() => keep(drilled.id, null)}
            />
          </SettingDrill>
        ) : (
          <>
            <SettingGroup
              title="What Run starts"
              headingLevel={3}
              note="Run starts the first; the rest are in its list. An agent runs the first unless it’s told otherwise."
              action={
                <Button variant="quiet" size="small" icon="plus" onClick={onAdd}>
                  Add
                </Button>
              }
            >
              <SettingItems label="What Run starts">
                {(all ? order : order.slice(0, SHOWN)).map((one, at) => {
                  const label = one.name ?? one.command
                  return (
                    <SettingItem
                      key={one.id}
                      icon={at === 0 ? 'play' : 'terminal'}
                      name={one.name ?? <code>{one.command}</code>}
                      {...(one.name === undefined ? {} : { detail: one.command, mono: true })}
                      aside={one.about.split(' · ')[0]}
                      actions={
                        <>
                          {at > 0 && (
                            <IconButton
                              icon="play"
                              size="small"
                              label={`Make ${label} what Run starts`}
                              onClick={() => put([one.id, ...ids.filter((id) => id !== one.id)])}
                            />
                          )}
                          <IconButton icon="pencil" size="small" label={`Change ${label}`} onClick={() => onEdit(one.id)} />
                          <IconButton
                            icon="close"
                            size="small"
                            label={`Take out ${label}`}
                            onClick={() => setOrder(order.filter((it) => it.id !== one.id))}
                          />
                        </>
                      }
                    />
                  )
                })}
              </SettingItems>
              <Button variant="quiet" size="small" style={{ justifySelf: 'start' }} aria-expanded={all} onClick={() => setAll(!all)}>
                {all ? 'Fewer' : `All ${order.length}`}
              </Button>
            </SettingGroup>
            <SettingGroup title="Setup and teardown" headingLevel={3}>
              <SettingItems label="Setup and teardown">
                {setups.map((one) => (
                  <SettingItem
                    key={one.id}
                    icon="folder"
                    name={one.name}
                    detail={
                      one.setup === null
                        ? 'Nothing to set up'
                        : `${one.setup.commands.length} commands · ${one.setup.copy.length} files copied`
                    }
                    {...(one.setup?.by === 'agent' ? { aside: 'By an agent' } : {})}
                    onOpen={() => setOpened(one.id)}
                  />
                ))}
              </SettingItems>
            </SettingGroup>
            <SettingGroup title="Where its work goes" headingLevel={3}>
              <SettingList>
                <SettingRow
                  title="Worktrees"
                  note={<Code>~/Althar/althar</Code>}
                  mark={<Icon name="folder" size={15} style={{ color: 'var(--t-3)' }} />}
                >
                  {({ labelledBy }) => (
                    <Button size="small" aria-describedby={labelledBy} onClick={onWorksIn}>
                      Change
                    </Button>
                  )}
                </SettingRow>
              </SettingList>
            </SettingGroup>
          </>
        )}
      </SettingsLayout>
    </div>
  )
}

const meta = {
  title: 'Setup/Running page',
  component: Page,
  parameters: { layout: 'fullscreen' },
  args: { onWorksIn: fn(), onAdd: fn(), onEdit: fn() },
} satisfies Meta<typeof Page>
export default meta
type Story = StoryObj<typeof meta>

/** Dozens to run, the first few in sight and the rest a press away; each repository's setup; where its work goes. */
export const LongList: Story = {
  play: async ({ args, canvasElement }) => {
    const c = within(canvasElement)
    const list = within(c.getByRole('list', { name: 'What Run starts' }))
    await expect(list.getAllByRole('listitem')).toHaveLength(SHOWN)
    await userEvent.click(c.getByRole('button', { name: `All ${LONG.length}` }))
    await expect(list.getAllByRole('listitem')).toHaveLength(LONG.length)
    await userEvent.click(c.getByRole('button', { name: 'Change' }))
    await expect(args.onWorksIn).toHaveBeenCalledOnce()
  },
}

/** The same, at night. */
export const LongListDark: Story = { ...LongList, globals: { theme: 'dark' } }

/** One made what Run starts goes to the top. */
export const MadeFirst: Story = {
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await userEvent.click(c.getByRole('button', { name: 'Make Public site what Run starts' }))
    const first = within(c.getByRole('list', { name: 'What Run starts' })).getAllByRole('listitem')[0]!
    await expect(first).toHaveTextContent('Public site')
  },
}

/** A repository's setup, opened in place of the page, and back. */
export const SetupOpened: Story = {
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await userEvent.click(c.getByRole('button', { name: /By an agent/ }))
    await expect(c.getByRole('heading', { name: 'althar' })).toBeVisible()
    await expect(c.getByText('The lead starts, and the task works')).toBeVisible()
    // The way back, not the side's own Running.
    await userEvent.click(c.getAllByRole('button', { name: 'Running' }).find((one) => !one.hasAttribute('aria-current'))!)
    await expect(c.getByRole('list', { name: 'Setup and teardown' })).toBeVisible()
  },
}
