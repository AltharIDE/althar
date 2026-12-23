import { expect, test } from 'vite-plus/test'

import { lastElectron, older, unknownTo } from '../../../native/scripts/package/storeKnown'

/* Whether a native release may be cut: the last Electron release has to know every migration of its store. */

const release = (tag_name: string, given: { readonly draft?: boolean; readonly prerelease?: boolean } = {}) => ({
  tag_name,
  draft: false,
  prerelease: false,
  ...given,
})

test('the last Electron release is the newest published one of the app, by version, before the first native one', () => {
  const releases = [
    release('host-v0.5.0'),
    release('v0.13.0', { draft: true }),
    release('v0.12.2-beta.1', { prerelease: true }),
    release('v0.9.4'),
    release('v0.12.1'),
    release('v0.12.0'),
  ]
  expect(lastElectron(releases, null)).toBe('v0.12.1')
  expect(lastElectron([release('v1.1.0'), release('v1.0.0'), ...releases], '1.0.0')).toBe('v0.12.1')
  expect(lastElectron([release('host-v0.5.0')], null)).toBeUndefined()
  expect([older('0.9.0', '0.12.0'), older('v1.0.0', 'v0.12.0'), older('0.12.0', '0.12.0')]).toEqual([true, false, false])
})

test('names each migration that release lacks, wherever in the order it is, and nothing else in the folder', () => {
  const ours = ['0119_helper_asks.ts', '0120_instructions.ts', '0121_toward_asked.ts', 'index.ts', 'README.md']
  expect(unknownTo(['0119_helper_asks.ts', 'index.ts'], ours)).toEqual(['0120_instructions.ts', '0121_toward_asked.ts'])
  expect(unknownTo(['0120_instructions.ts', '0121_toward_asked.ts'], ours)).toEqual(['0119_helper_asks.ts'])
  expect(unknownTo([...ours, '0122_computer_chats.ts'], ours)).toEqual([])
})
