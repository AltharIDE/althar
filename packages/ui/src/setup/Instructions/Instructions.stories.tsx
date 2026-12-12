import type { Meta, StoryObj } from '@storybook/react-vite'
import { type ReactNode, useState } from 'react'
import { expect, fn, userEvent, within } from 'storybook/test'

import { InSettingsPage } from '../SettingParts/inSettingsPage'
import { Instructions, type InstructionsProps, InstructionsShown } from './Instructions'

/* What a person tells every agent that plans and talks with them, as Settings keeps it. */
const KEPT = [
  'Write in British English, and keep replies short: a line or two unless I ask for more.',
  '',
  'Run the tests with `bun run test` before you say something works.',
  'Ask me before adding a dependency.',
].join('\n')

/* As a consumer holds them: what is written until it is saved, and what is kept. */
function Held(args: InstructionsProps) {
  const [kept, setKept] = useState(args.value)
  const [draft, setDraft] = useState<string | null>(args.changed ? `${args.value}\nAnd one more.` : null)
  return (
    <Instructions
      {...args}
      value={draft ?? kept}
      changed={draft !== null && draft !== kept}
      onChange={(value) => {
        setDraft(value)
        args.onChange(value)
      }}
      onSave={() => {
        if (draft !== null) setKept(draft.trim())
        setDraft(null)
        args.onSave()
      }}
      onCancel={() => {
        setDraft(null)
        args.onCancel()
      }}
    />
  )
}

/* On a section's sheet, at a page's width, as it sits in Settings. */
function Sheet({ children }: { children: ReactNode }) {
  return <div style={{ width: 640, padding: '18px 22px', borderRadius: 12, background: 'var(--n-1)' }}>{children}</div>
}

const meta = {
  title: 'Setup/Instructions',
  component: Instructions,
  args: { value: KEPT, changed: false, onChange: fn(), onSave: fn(), onCancel: fn(), limit: 4000 },
  render: (args) => (
    <Sheet>
      <Held {...args} />
    </Sheet>
  ),
} satisfies Meta<typeof Instructions>
export default meta
type Story = StoryObj<typeof meta>

/** As they are kept: the words, how long they may be, and nothing to save. */
export const AsKept: Story = {
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.getByRole('textbox', { name: 'Instructions' })).toHaveValue(KEPT)
    await expect(c.getByText('Up to 4,000 characters')).toBeVisible()
    await expect(c.queryByRole('button', { name: 'Save' })).toBeNull()
  },
}

/** The same, at night. */
export const AsKeptDark: Story = { ...AsKept, globals: { theme: 'dark' } }

/** None yet: what goes in it, said in the field. */
export const None: Story = {
  args: { value: '' },
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.getByPlaceholderText(/How you like agents to work and talk with you/)).toBeVisible()
  },
}

/** Changed, Save and Cancel show beside how long they may be; saved, they go; Escape puts back what is kept. */
export const Changing: Story = {
  play: async ({ args, canvasElement }) => {
    const c = within(canvasElement)
    const field = c.getByRole('textbox', { name: 'Instructions' })
    await userEvent.type(field, '\nNever force-push.')
    await expect(c.getByRole('button', { name: 'Cancel' })).toBeVisible()
    await userEvent.click(c.getByRole('button', { name: 'Save' }))
    await expect(args.onSave).toHaveBeenCalled()
    await expect(c.queryByRole('button', { name: 'Save' })).toBeNull()
    await userEvent.type(field, ' Or do.')
    await userEvent.keyboard('{Escape}')
    await expect(args.onCancel).toHaveBeenCalled()
    await expect(field).toHaveValue(`${KEPT}\nNever force-push.`)
  },
}

/** Written and not saved yet, as the person left it on another section. */
export const Changed: Story = { args: { changed: true } }

/** The same, at night. */
export const ChangedDark: Story = { ...Changed, globals: { theme: 'dark' } }

/** Close to how long they may be, it says how many characters are left, in the same place; the field stops there. */
export const NearTheLimit: Story = {
  args: { limit: KEPT.length + 20 },
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.getByText('20 characters left')).toBeVisible()
    await userEvent.type(c.getByRole('textbox', { name: 'Instructions' }), ' '.repeat(30))
    await expect(c.getByText('0 characters left')).toBeVisible()
  },
}

/** A save that didn't hold says why, at the field. */
export const Failed: Story = {
  args: { changed: true, error: 'Instructions are at most 4,000 characters.' },
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.getByRole('textbox', { name: 'Instructions' })).toHaveAttribute('aria-invalid', 'true')
  },
}

/** On a settings page: the field is the section's white panel, how long they may be quiet at its foot, Save beside it. */
export const OnASettingsPage: Story = {
  args: { changed: true },
  render: (args) => (
    <InSettingsPage.Provider value>
      <div style={{ width: 680, padding: 24, background: 'var(--n-2)' }}>
        <Held {...args} />
      </div>
    </InSettingsPage.Provider>
  ),
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.getByRole('textbox', { name: 'Instructions' })).toHaveValue(`${KEPT}\nAnd one more.`)
    await expect(c.getByText('Up to 4,000 characters')).toBeVisible()
    await expect(c.getByRole('button', { name: 'Save' })).toBeVisible()
  },
}

/** The same, with a save that didn't hold: the panel says it, and why, under it. */
export const OnASettingsPageFailed: Story = {
  ...OnASettingsPage,
  args: { changed: true, error: 'Instructions are at most 4,000 characters.' },
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.getByRole('textbox', { name: 'Instructions' })).toHaveAttribute('aria-invalid', 'true')
    await expect(c.getByText('Instructions are at most 4,000 characters.')).toBeVisible()
  },
}

/** Only to be read: those for every project, in a project's settings. */
export const Shown: Story = {
  render: () => (
    <Sheet>
      <InstructionsShown body={KEPT} />
    </Sheet>
  ),
}

/** The same, at night. */
export const ShownDark: Story = { ...Shown, globals: { theme: 'dark' } }
