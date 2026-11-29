import { createHash } from 'node:crypto'
import { mkdirSync, symlinkSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'

import { describe, expect, it } from 'vitest'

import { homeCopyFile } from '../src/homeCopyFile'
import { workerTestDirectory as temporary } from './workerTestFiles'

describe('a worker task’s file, read from the home’s copy', () => {
  it('reads what the worker would send, and nothing beyond the folder', async () => {
    const root = temporary()
    const folder = join(root, 'task')
    mkdirSync(join(folder, 'src'), { recursive: true })
    mkdirSync(join(folder, '.git'))
    writeFileSync(join(folder, 'src', 'app.ts'), 'export {}\n')
    writeFileSync(join(folder, '.git', 'config'), 'secret\n')
    writeFileSync(join(root, 'outside.txt'), 'not the task’s\n')
    symlinkSync(join(root, 'outside.txt'), join(folder, 'escape.txt'))
    const read = await homeCopyFile(folder, 'src/app.ts')
    expect(Buffer.from(read?.bytes ?? []).toString()).toBe('export {}\n')
    expect(read?.sha256).toBe(createHash('sha256').update('export {}\n').digest('hex'))
    for (const path of ['.git/config', '../outside.txt', 'escape.txt', 'src', 'missing.ts', '/etc/passwd'])
      expect(await homeCopyFile(folder, path)).toBeNull()
  })
})
