import { expect, it } from 'vitest'

import { unpackerOf } from '../../../src/main/system/unpacked'

it('finds what unpacked the AppImage past the script between, and nothing of the person’s', () => {
  const image = '/home/me/Althar.AppImage'
  const processes = new Map([
    [30, { program: '/usr/bin/bash', parent: 20 }],
    [20, { program: image, parent: 10 }],
    [10, { program: '/usr/bin/gnome-shell', parent: 1 }],
  ])
  const says = (pid: number) => processes.get(pid)
  expect(unpackerOf(image, 30, says)).toBe(20)
  expect(unpackerOf(image, 20, says)).toBe(20)
  expect(unpackerOf(image, 10, says)).toBeUndefined()
})
