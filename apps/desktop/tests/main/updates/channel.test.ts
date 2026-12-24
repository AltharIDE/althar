import { describe, expect, it } from 'vitest'

import { CHANNEL, orPatches } from '../../../src/main/updates/channel'

/* Which feed is read, whatever of the two a release has. What each then says is electron-updater's (tests/scripts/releaseFeeds.test.ts). */

const missing = Object.assign(new Error('Cannot find althar-linux.yml in the latest release artifacts'), {
  code: 'ERR_UPDATER_CHANNEL_FILE_NOT_FOUND',
})

/** Asks, each feed answering as `says` has it: which were read, in order, and how the updater is left. */
const asked = async (says: Readonly<Record<string, string | Error>>, cantBeHere = false) => {
  const updater = { channel: CHANNEL, allowDowngrade: false }
  const read: Array<string> = []
  const found = await orPatches(
    updater,
    async () => {
      read.push(updater.channel)
      const said = says[updater.channel]!
      if (said instanceof Error) throw said
      return said
    },
    () => cantBeHere,
  ).catch((error: unknown) => error)
  return { found, read, updater }
}

describe('the feed the updater reads', () => {
  it('is ours, and the other only where what ours names can’t be here', async () => {
    expect(await asked({ althar: '0.15.0', latest: '0.14.1' })).toMatchObject({ found: '0.15.0', read: ['althar'] })
    expect(await asked({ althar: '0.15.0', latest: '0.14.1' }, true)).toMatchObject({ found: '0.14.1', read: ['althar', 'latest'] })
  })

  it('is the other where a release has none by our name, and ours again after', async () => {
    const { found, read, updater } = await asked({ althar: missing, latest: '0.14.1' })
    expect([found, read]).toEqual(['0.14.1', ['althar', 'latest']])
    expect(updater).toEqual({ channel: 'althar', allowDowngrade: false })
  })

  it('stays ours where the ask failed otherwise, as with no connection', async () => {
    const offline = new Error('net::ERR_INTERNET_DISCONNECTED')
    expect(await asked({ althar: offline, latest: '0.14.1' })).toMatchObject({ found: offline, read: ['althar'] })
  })
})
