import type { Meta, StoryObj } from '@storybook/react-vite'
import type { CSSProperties, ReactNode } from 'react'

/*
 * The scrollbars base.css gives everything that scrolls, as Electron draws
 * them. Storybook's other shots have them hidden, as headless Chromium does;
 * the conformance suite takes these with them shown (`SCROLLBARS_SHOWN` in
 * apps/native/conformance/web/capture.ts).
 */

const meta = {
  title: 'Foundations/Scrollbars',
} satisfies Meta
export default meta
type Story = StoryObj<typeof meta>

const box: CSSProperties = {
  width: 200,
  height: 140,
  overflow: 'auto',
  background: 'var(--n-1)',
  boxShadow: 'inset 0 0 0 1px var(--line)',
}

/** What a box holds, wide and tall as it says: its right and bottom edges show how much of it the scrollbars leave. */
function Held({ wide, tall }: { wide: number | string; tall: number }) {
  return <div style={{ width: wide, height: tall, boxSizing: 'border-box', border: '4px solid var(--n-4)' }} />
}

function Row({ children }: { children: ReactNode }) {
  return <div style={{ display: 'flex', alignItems: 'flex-start', gap: 16 }}>{children}</div>
}

/** Down, across and both ways, each beside its content and only where it overflows. */
export const Shown: Story = {
  render: () => (
    <Row>
      <div style={box}>
        <Held wide="auto" tall={132} />
      </div>
      <div style={box}>
        <Held wide="auto" tall={600} />
      </div>
      <div style={box}>
        <Held wide={480} tall={400} />
      </div>
      <div style={{ ...box, height: 'auto' }}>
        <Held wide={480} tall={60} />
      </div>
    </Row>
  ),
}

/** `scrollbar-width`: as thick as the system has them, thin as everything of Althar's is, and none. */
export const Widths: Story = {
  render: () => (
    <Row>
      <div style={{ ...box, scrollbarWidth: 'auto' }}>
        <Held wide={480} tall={400} />
      </div>
      <div style={{ ...box, scrollbarWidth: 'thin' }}>
        <Held wide={480} tall={400} />
      </div>
      <div style={{ ...box, scrollbarWidth: 'none' }}>
        <Held wide={480} tall={400} />
      </div>
    </Row>
  ),
}

/** A colour of its own, a stable gutter either side of what fits, and one too short for its arrows whole. */
export const Said: Story = {
  render: () => (
    <Row>
      <div style={{ ...box, scrollbarColor: 'var(--live) var(--n-3)' }}>
        <Held wide="auto" tall={600} />
      </div>
      <div style={{ ...box, scrollbarGutter: 'stable both-edges' }}>
        <Held wide="auto" tall={100} />
      </div>
      <div style={{ ...box, height: 20 }}>
        <Held wide="auto" tall={600} />
      </div>
    </Row>
  ),
}

const LINES =
  'Refunds go out twice when the webhook is retried. Keep the key the provider sends, look it up before a refund is made, and answer the second call with the first one’s result. Leave the export as it is, and say in the changelog which versions had it.'

/** Words written in a field wrap beside its scrollbar once they are taller than it, and to its edge where they fit. */
export const Written: Story = {
  render: () => (
    <Row>
      {[LINES, LINES.slice(0, 49)].map((words) => (
        <textarea
          key={words.length}
          aria-label="Tell the lead"
          defaultValue={words}
          style={{
            display: 'block',
            width: 200,
            height: 80,
            padding: 0,
            fontSize: 13,
            lineHeight: '20px',
            resize: 'none',
            background: 'var(--n-1)',
          }}
        />
      ))}
    </Row>
  ),
}
