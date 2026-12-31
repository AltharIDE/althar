import { render, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { LinkCopied } from '../../../../src/renderer/shared/links/LinkCopied'
import { useCopyTaskLink } from '../../../../src/renderer/shared/links/useCopyTaskLink'

/* Copy link, as a press: "Link copied" is said as it is pressed, and the clipboard holds the link, ids only. */

const TASK = `task_${'a1'.repeat(16)}`
const PROJECT = `proj_${'0f'.repeat(16)}`

function Copy() {
  const copyLink = useCopyTaskLink()
  return (
    <>
      <button type="button" onClick={() => copyLink(TASK, PROJECT)}>
        Copy link
      </button>
      <LinkCopied />
    </>
  )
}

const clipboard = (writeText: (text: string) => Promise<void>) => vi.stubGlobal('navigator', { clipboard: { writeText } })

afterEach(() => vi.unstubAllGlobals())

describe('Copy link', () => {
  it('says Link copied at once, while the clipboard is still written, and copies the ids alone', async () => {
    let written = (): void => undefined
    const writeText = vi.fn(() => new Promise<void>((resolve) => (written = resolve)))
    clipboard(writeText)
    render(<Copy />)
    await userEvent.click(screen.getByRole('button', { name: 'Copy link' }))
    // Said before the clipboard has answered.
    expect(screen.getByRole('status').textContent).toBe('Link copied')
    expect(writeText).toHaveBeenCalledWith(`althar://task?id=${TASK}&project=${PROJECT}`)
    written()
    expect(screen.getByRole('status').textContent).toBe('Link copied')
  })

  it('says so instead where the clipboard refuses it', async () => {
    clipboard(vi.fn(() => Promise.reject(new Error('Denied'))))
    render(<Copy />)
    await userEvent.click(screen.getByRole('button', { name: 'Copy link' }))
    await waitFor(() => expect(screen.getByRole('status').textContent).toBe('Couldn’t copy the link'))
  })
})
