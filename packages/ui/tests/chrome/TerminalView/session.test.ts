import { expect, it } from 'vitest'

import { TerminalSession } from '../../../src/chrome/TerminalView/session'

it('takes a title as long as a program means, lets a longer one go by, and prints what comes after either', async () => {
  const session = new TerminalSession({ onData: () => {}, onResize: () => {}, platform: 'linux' })
  const titles: string[] = []
  session.term.onTitleChange((title) => titles.push(title))
  session.write('\x1b]0;building\x07a')
  session.write(`\x1b]0;${'t'.repeat(100_000)}\x07b`)
  await new Promise<void>((done) => session.term.write('', done))
  expect(titles).toEqual(['building'])
  expect(session.term.buffer.active.getLine(0)?.translateToString(true)).toBe('ab')
  session.dispose()
})
