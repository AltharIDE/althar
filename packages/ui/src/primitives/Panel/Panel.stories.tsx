import type { Meta, StoryObj } from '@storybook/react-vite'

import { States } from '../../storybook/States'
import { Button } from '../Button/Button'
import { Field } from '../Field/Field'
import { FormRow } from '../FormRow/FormRow'
import { Panel, type PanelProps } from './Panel'

/* the section form; the form form is its own story */
type SectionArgs = Extract<PanelProps, { as?: 'section' }>

const meta = {
  title: 'Primitives/Panel',
  component: Panel,
  parameters: { layout: 'padded' },
  decorators: [(Story) => <div style={{ maxWidth: 720 }}>{Story()}</div>],
  args: {
    kicker: 'Kestrel · settings',
    title: 'This project',
    lede: 'For every task in it.',
    foot: 'Changes apply to tasks started after them.',
    children: (
      <FormRow label="Name" note="You can rename it any time." htmlFor="panel-name">
        <Field id="panel-name" defaultValue="Kestrel" />
      </FormRow>
    ),
  },
} satisfies Meta<SectionArgs>
export default meta
type Story = StoryObj<typeof meta>

/** As a form, with the buttons that submit it in the foot. */
export const AsAForm: Story = {
  render: (args) => (
    <Panel
      as="form"
      kicker={args.kicker}
      title={args.title}
      onSubmit={(e) => e.preventDefault()}
      foot={
        <>
          <span style={{ flex: 1 }}>{args.foot}</span>
          <Button variant="quiet">Cancel</Button>
          <Button type="submit">Save</Button>
        </>
      }
    >
      {args.children}
    </Panel>
  ),
}

export const AllStates: Story = {
  render: (args) => (
    <States
      size="thread"
      cells={[
        { state: 'default', node: <Panel {...args} /> },
        {
          state: 'bare',
          // A field of its own id: two with one id, and the first label would name only the first of them.
          node: (
            <Panel {...args} kicker={undefined} lede={undefined} foot={undefined}>
              <FormRow label="Name" note="You can rename it any time." htmlFor="panel-name-bare">
                <Field id="panel-name-bare" defaultValue="Kestrel" />
              </FormRow>
            </Panel>
          ),
        },
      ]}
    />
  ),
}
