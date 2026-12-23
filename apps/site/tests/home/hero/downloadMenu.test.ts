import { describe, expect, it, vi } from 'vite-plus/test'

import { copyText } from '../../../src/home/hero/DownloadMenu'

/*
 * Homebrew's line in the download menu: its button says Copied only once
 * the clipboard has the line, and where it refuses, the line is selected
 * for the reader instead (DownloadMenu.tsx).
 */

describe("the download menu's copy", () => {
  it('is copied once the clipboard has taken the line', async () => {
    const writeText = vi.fn(() => Promise.resolve())
    await expect(copyText('brew install --cask althar', { writeText })).resolves.toBe(true)
    expect(writeText).toHaveBeenCalledWith('brew install --cask althar')
  })

  it('is not copied where the clipboard refuses it, as an insecure page or a denied permission does', async () => {
    const writeText = vi.fn(() => Promise.reject(new DOMException('Write permission denied.', 'NotAllowedError')))
    await expect(copyText('brew install --cask althar', { writeText })).resolves.toBe(false)
  })

  it('is not copied where the page has no clipboard', async () => {
    await expect(copyText('brew install --cask althar', undefined)).resolves.toBe(false)
  })
})
