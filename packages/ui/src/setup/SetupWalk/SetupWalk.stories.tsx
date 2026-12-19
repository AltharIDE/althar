import type { Meta, StoryObj } from '@storybook/react-vite'
import { expect, within } from 'storybook/test'

import { SetupBoard, type SetupStage } from './SetupBoard'
import { SetupField, SetupMethod } from './SetupFields'
import { SetupCommand, SetupFailed, SetupHostKey, SetupSteps } from './SetupSteps'

/** A setup walk as Connect a workspace and Add a worker draw it: the drawing, what it asks for, and its steps. */
function Walk({ stage, found = false, steps = false }: { stage: SetupStage; found?: boolean; steps?: boolean }) {
  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 16, width: 612, padding: 24 }}>
      <SetupBoard
        stage={stage}
        how="ssh"
        here={{ icon: 'house', name: 'This Mac', where: 'Keeps your projects' }}
        there={{ icon: 'worker', name: 'build-box', where: 'build@build-box', found }}
      />
      {steps ? (
        <SetupSteps
          label="Setting up build-box"
          steps={[
            { label: 'Reach the machine', state: 'done' },
            { label: 'Look it over', state: 'done', detail: 'Linux · arm64 · 62 GB free' },
            {
              label: 'Install the worker',
              state: stage === 'refused' ? 'failed' : 'now',
              detail: stage === 'refused' ? null : 'Downloading · 62 of 148 MB',
              progress: stage === 'refused' ? undefined : { fraction: 0.42 },
              children: stage === 'refused' && (
                <SetupFailed
                  title="The release couldn’t get to build-box."
                  body="Check its connection, then try again:"
                  command="curl -I https://releases.althar.dev"
                />
              ),
            },
            { label: 'Start its service', state: 'later' },
          ]}
        />
      ) : (
        <>
          <SetupMethod
            label="How to add it"
            value="ssh"
            onChange={() => undefined}
            options={[
              { value: 'ssh', label: 'Over SSH' },
              { value: 'code', label: 'With a code' },
            ]}
          />
          <SetupField label="SSH address" help="As you would type it after ssh." mono defaultValue="build@build-box" />
        </>
      )}
    </div>
  )
}

const meta = {
  title: 'Setup/Setup walk',
  component: Walk,
  parameters: { layout: 'fullscreen' },
} satisfies Meta<typeof Walk>
export default meta
type Story = StoryObj<typeof meta>

/** Typed, not yet reached: the new card in pencil, the line drafted. */
export const Typed: Story = {
  args: { stage: 'draft' },
  play: async ({ canvasElement }) => {
    await expect(within(canvasElement).getByLabelText('SSH address')).toHaveValue('build@build-box')
  },
}

/** Its steps as they go, the line being walked. */
export const Running: Story = { args: { stage: 'checking', found: true, steps: true } }

/** A step that stopped: the line broken, what to do under it. */
export const Failed: Story = { args: { stage: 'refused', found: true, steps: true } }

/** Connected. */
export const Connected: Story = { args: { stage: 'connected', found: true } }

/** Steps for the person to take, each numbered, with its line to copy. */
export const Numbered: Story = {
  args: { stage: 'empty' },
  render: () => (
    <div style={{ width: 612, padding: 24 }}>
      <SetupSteps
        label="Add a worker by hand"
        numbered
        steps={[
          {
            label: 'Enroll the worker’s certificate.',
            state: 'later',
            children: <SetupCommand command="althar workers enroll --certificate worker.pem" />,
          },
          {
            label: 'Start the worker, and leave it running.',
            state: 'later',
            children: <SetupCommand command="./althar-worker --watch" />,
          },
        ]}
      />
    </div>
  ),
}

/** A machine's key, the first time: the person's to trust. */
export const HostKey: Story = {
  args: { stage: 'draft' },
  render: () => (
    <div style={{ width: 612, padding: 24 }}>
      <SetupSteps
        label="Setting up build-box"
        steps={[
          {
            label: 'Reach the machine',
            state: 'now',
            asks: true,
            children: (
              <SetupHostKey
                kicker="First time on this machine"
                what="Is this build-box’s key?"
                fingerprint="SHA256:nThbg6kXUpJWGl7E1IGOCspRomTxdCARLviKw6E5SY8"
              >
                The machine prints it.
              </SetupHostKey>
            ),
          },
          { label: 'Look it over', state: 'later' },
        ]}
      />
    </div>
  ),
}
