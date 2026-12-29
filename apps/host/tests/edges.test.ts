import { describe, expect, it } from 'vitest'

import { fileErrorCode, HostError, storageFailure } from '../src/config/errors'
import { releaseInfo } from '../src/updates/info'
import { joinedWords, unreachableWords } from '../src/worker/workerReach'

describe('a failure the host can say', () => {
  it('passes a host error through, and names any other failure as storage', () => {
    const error = new HostError({ code: 'WrongKey', message: 'The key does not open this vault.' })
    expect(storageFailure(error)).toBe(error)
    expect(storageFailure(new Error('disk full')).code).toBe('StorageUnavailable')
    expect(storageFailure('disk full').message).toContain('private host files')
    expect(fileErrorCode(Object.assign(new Error('denied'), { code: 'EACCES' }))).toBe('EACCES')
    expect(fileErrorCode(new Error('denied'))).toBeUndefined()
    expect(fileErrorCode(null)).toBeUndefined()
    expect(fileErrorCode({ code: 13 })).toBeUndefined()
  })
})

describe('the release this machine builds', () => {
  it('uses this machine’s arch when none is named, and the one that is', () => {
    const other = process.arch === 'arm64' ? 'x64' : 'arm64'
    const descriptor = Object.getOwnPropertyDescriptor(process, 'arch')
    expect(releaseInfo().arch).toBe(process.arch === 'arm64' ? 'arm64' : 'x64')
    expect(releaseInfo('x64').arch).toBe('x64')
    expect(releaseInfo('arm64').arch).toBe('arm64')
    Object.defineProperty(process, 'arch', { configurable: true, value: other })
    try {
      expect(releaseInfo().arch).toBe(other)
    } finally {
      if (descriptor !== undefined) Object.defineProperty(process, 'arch', descriptor)
    }
  })
})

describe('why a worker cannot reach its workspace', () => {
  it('names something else answering, a workspace that refused this worker, and one that joined but cannot connect', () => {
    const words = unreachableWords(
      [
        { address: '10.0.0.8:6770', result: 'not-home' },
        { address: '10.0.0.9:6770', result: 'rejected' },
      ],
      { addresses: ['10.0.0.2'], tailscale: false },
    )
    expect(words).toContain('something other than the workspace answered at 10.0.0.8:6770')
    expect(words).toContain('the workspace at 10.0.0.9:6770 didn’t take this worker')
    expect(words).toContain('remove it in Settings › Computers')
    expect(unreachableWords([], { addresses: ['10.0.0.2'], tailscale: false })).toContain('Can’t reach the workspace: .')
    const joined = joinedWords([{ address: '10.1.0.4:6771', result: 'refused' }], { addresses: ['10.0.0.2'], tailscale: false })
    expect(joined).toContain('Joined the workspace, but can’t connect')
    expect(joined).toContain('port 6771')
    expect(joined).toContain('or run Tailscale on both')
    const rejected = joinedWords([{ address: 'studio:1', result: 'rejected' }], { addresses: ['100.64.1.2'], tailscale: true })
    expect(rejected).toContain('didn’t take this worker’s certificate')
    expect(rejected).not.toContain('or run Tailscale')
    expect(joinedWords([{ address: 'not a socket', result: 'failed' }], { addresses: [], tailscale: false })).toContain('port 6770')
  })
})
