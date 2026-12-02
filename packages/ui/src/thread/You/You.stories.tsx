import type { Meta, StoryObj } from '@storybook/react-vite'

import { expect, fn, userEvent, waitFor, within } from 'storybook/test'

import { Issue, IssueRef } from '../../coordinator/Issue/Issue'
import { FROM_231, MER_231 } from '../../fixtures/work/coordinator'
import { SHOT_AFTER, SHOT_BEFORE } from '../../fixtures/thread/shots'
import { Brand } from '../../foundations/brands/brands'
import { AttachmentKind, Delivery } from '../../foundations/vocabulary'
import { threadDecorator } from '../../storybook/ThreadFrame'
import { ThreadShellProvider } from '../Shell/Shell'
import { You } from './You'
import { States, statesOn } from '../../storybook/States'

const meta = {
  title: 'Thread/You',
  component: You,
  decorators: [threadDecorator],
  args: { at: '2h ago', children: 'Refunds should rate-limit like charges do. Match the headers exactly.' },
} satisfies Meta<typeof You>
export default meta
type Story = StoryObj<typeof meta>

export const Message: Story = {}
export const WithAttachments: Story = {
  args: {
    children: 'The spec and the response partners expect. The pasted bit is the current limiter config.',
    attach: [
      { id: 'spec', kind: AttachmentKind.File, name: 'rate-limits.md', meta: '4 KB' },
      {
        id: 'shot',
        kind: AttachmentKind.Image,
        name: '429-response.png',
        meta: '1280 × 720 · 84 KB',
        alt: 'A 429 response with a Retry-After header',
      },
      { id: 'paste', kind: AttachmentKind.Paste, name: 'Pasted text', meta: '38 lines' },
    ],
    onOpenAttachment: fn(),
  },
}
/** Sent with a PDF, a log and a folder beside a screenshot: each file a chip with its size, still, as Althar copied it for the lead. */
export const WithFilesAndFolder: Story = {
  args: {
    children: 'Here is the spec, the failing run and the fixtures it used.',
    attach: [
      {
        id: 'shot',
        kind: AttachmentKind.Image,
        name: 'checkout-error.png',
        src: SHOT_BEFORE.src,
        thumb: SHOT_BEFORE.src,
        meta: '1440 × 900 · 212 KB',
      },
      { id: 'pdf', kind: AttachmentKind.File, name: 'refund-spec.pdf', meta: '1.2 MB' },
      { id: 'log', kind: AttachmentKind.File, name: 'checkout-errors.log', meta: '48 KB' },
      { id: 'dir', kind: AttachmentKind.Folder, name: 'fixtures', meta: '14 files · 320 KB' },
    ],
  },
}
const IMAGES = [
  {
    id: 'before',
    kind: AttachmentKind.Image as const,
    name: 'refunds-before.png',
    src: SHOT_BEFORE.src,
    thumb: SHOT_BEFORE.src,
    meta: '1440 × 900',
  },
  {
    id: 'after',
    kind: AttachmentKind.Image as const,
    name: 'refunds-after.png',
    src: SHOT_AFTER.src,
    thumb: SHOT_AFTER.src,
    meta: '1440 × 900',
  },
]
const openImage = fn()

/** Images you sent with it, drawn from their smaller copies: each opens full size, with the message's others a key away. */
export const WithImages: Story = {
  decorators: [(Story) => <ThreadShellProvider value={{ openImage }}>{Story()}</ThreadShellProvider>],
  args: { children: 'The refund button moved between these two.', attach: IMAGES },
  play: async ({ canvasElement }) => {
    await userEvent.click(within(canvasElement).getByRole('button', { name: 'View refunds-after.png' }))
    await expect(openImage).toHaveBeenCalledWith(IMAGES[1], IMAGES)
  },
}
/** Images sent with nothing written: no bubble of words under them. */
export const ImagesOnly: Story = {
  args: { children: '', attach: IMAGES.slice(0, 1) },
  play: async ({ canvasElement }) => {
    await expect(canvasElement.querySelector('p')).toBeNull()
  },
}
/** A strip of a screen, far wider than the chip: shown whole, not cropped to its empty middle. */
const STRIP = `data:image/svg+xml,${encodeURIComponent(
  '<svg xmlns="http://www.w3.org/2000/svg" width="677" height="91"><rect width="677" height="91" fill="#f4f2ec"/><rect x="25" y="14" width="626" height="60" rx="10" fill="#fbfaf7" stroke="#e4e0d6"/><circle cx="46" cy="33" r="4" fill="#3b4bdb"/><text x="62" y="38" font-family="sans-serif" font-size="14" font-weight="600" fill="#1d1b16">Worker setup prototype</text><text x="62" y="60" font-family="sans-serif" font-size="12" fill="#6b665b">preview</text><text x="574" y="49" font-family="sans-serif" font-size="12" fill="#4b473e">Stop</text></svg>',
)}`
export const WideImage: Story = {
  args: {
    children: '.',
    attach: [{ id: 'strip', kind: AttachmentKind.Image, name: 'Screenshot 2026-11-27 at 00.11.png', src: STRIP, width: 677, height: 91 }],
  },
  play: async ({ canvasElement }) => {
    await expect(canvasElement.querySelector('img[data-whole]')).not.toBeNull()
  },
}
/** A picture that doesn't load: the picture icon, not an empty box. */
export const ImageThatDoesNotLoad: Story = {
  args: {
    children: '.',
    attach: [
      { id: 'gone', kind: AttachmentKind.Image, name: 'Screenshot.png', src: 'data:image/png;base64,AAAA', width: 1440, height: 900 },
    ],
  },
  play: async ({ canvasElement }) => {
    // A browser says the picture failed on its own; jsdom never loads one, so it is said here too.
    canvasElement.querySelector('img')?.dispatchEvent(new Event('error'))
    await waitFor(() => expect(canvasElement.querySelector('img')).toBeNull())
  },
}
/** Without onOpenAttachment, files and pastes are shown but do not open. Images still open with the shell's openImage. */
export const AttachmentsThatDoNotOpen: Story = { args: { ...WithAttachments.args, onOpenAttachment: undefined } }
/** Sent while the lead works: the lead reads it next. */
export const Queued: Story = {
  args: { delivery: Delivery.Queued, at: undefined, children: 'Title the PR “Rate-limit refunds like charges”.' },
}
/** Sent now, while the lead works: until it has stopped at a safe point to read it. */
export const Interrupting: Story = {
  args: { delivery: Delivery.Interrupting, at: undefined, children: 'Stop, the limiter belongs in charges.' },
}
/** No agent is on its way to read it, as when the lead couldn't start: Send again starts it to read it. */
export const NotSent: Story = {
  args: { delivery: Delivery.NotSent, at: undefined, children: 'my message not sending', onSendAgain: fn() },
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement)
    await expect(canvas.getByText('Not sent')).toBeVisible()
    await userEvent.click(canvas.getByRole('button', { name: 'Send again' }))
    await expect(args.onSendAgain).toHaveBeenCalledOnce()
  },
}
/** Its turn failed with the lead's service out of reach, and it waits for you: Try again sends it, as nothing else does. */
export const Held: Story = {
  args: { delivery: Delivery.Held, at: undefined, children: 'Push the fix to main.', onSendAgain: fn() },
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement)
    await expect(canvas.getByText('Waiting for you')).toBeVisible()
    await userEvent.click(canvas.getByRole('button', { name: 'Try again' }))
    await expect(args.onSendAgain).toHaveBeenCalledOnce()
  },
}
/** With no shell to open images in, and nothing to open files: every chip is still. */
export const NothingOpens: Story = {
  decorators: [(Story) => <ThreadShellProvider value={{}}>{Story()}</ThreadShellProvider>],
  args: { ...WithAttachments.args, onOpenAttachment: undefined },
}
export const Long: Story = {
  args: {
    children:
      'Two things before you start. Keep the limiter where it is, in charges, and import it rather than copying it. And add the test first, so we can see it fail on main before it passes on the branch.',
  },
}

const PR_1184 = {
  mark: Brand.GitHub,
  source: 'GitHub',
  id: 'PR #1184',
  title: 'Add idempotency keys to charges',
  href: 'https://github.com/meridian/api/pull/1184',
  meta: 'meridian/api · Merged',
}

/** A link you pasted: its key where you pasted it, and its card in the bubble under what you said, as part of the message. */
export const WithLink: Story = {
  args: {
    children: (
      <>
        Take <IssueRef {...FROM_231} /> next, once the limiter is in.
      </>
    ),
    unfurl: <Issue {...MER_231} />,
  },
}
/** Two links: a card each, one under the other, in the order they were pasted. */
export const WithLinks: Story = {
  args: {
    children: (
      <>
        Do <IssueRef {...FROM_231} /> the way <IssueRef mark={Brand.GitHub} id="#1184" /> did it for charges, keys and all.
      </>
    ),
    unfurl: (
      <>
        <Issue {...MER_231} />
        <Issue {...PR_1184} />
      </>
    ),
  },
}

export const AllStates: Story = {
  parameters: statesOn({ hover: 'button:first-child', focus: 'button:first-child', pressed: 'button:first-child' }),
  render: (args) => (
    <States
      size="thread"
      cells={[
        { state: 'message', node: <You {...args} /> },
        { state: 'queued', node: <You {...args} delivery={Delivery.Queued} at={undefined} /> },
        { state: 'interrupting', node: <You {...args} delivery={Delivery.Interrupting} at={undefined} /> },
        { state: 'not sent', node: <You {...args} delivery={Delivery.NotSent} at={undefined} onSendAgain={fn()} /> },
        { state: 'waiting for you', node: <You {...args} delivery={Delivery.Held} at={undefined} onSendAgain={fn()} /> },
        { state: 'attachments', node: <You {...args} {...WithAttachments.args} /> },
        { state: 'images', node: <You {...args} {...WithImages.args} /> },
        { state: 'images only', node: <You {...args} {...ImagesOnly.args} /> },
        { state: 'attachments, still', node: <You {...args} {...WithAttachments.args} onOpenAttachment={undefined} /> },
        { state: 'attachment, hover', force: 'hover', node: <You {...args} {...WithAttachments.args} /> },
        { state: 'attachment, focus', force: 'focus', node: <You {...args} {...WithAttachments.args} /> },
        { state: 'unfurled link', node: <You {...args} {...WithLink.args} /> },
        { state: 'unfurled links', node: <You {...args} {...WithLinks.args} /> },
        { state: 'unfurled link, queued', node: <You {...args} {...WithLink.args} delivery={Delivery.Queued} at={undefined} /> },
      ]}
    />
  ),
}
