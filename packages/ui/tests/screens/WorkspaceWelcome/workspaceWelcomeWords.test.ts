import { describe, expect, it } from 'vitest'

import { workspaceWelcomeText, olderLine } from '../../../src/screens/WorkspaceWelcome/WorkspaceWelcome'

/*
 * What a workspace's welcome says around its figures and its ways in: how many
 * repositories it found, what an update stops, and which update it asks for.
 */

const text = workspaceWelcomeText

describe('what a workspace’s welcome says', () => {
  it('says how many repositories a folder holds, while it looks, and where it couldn’t look', () => {
    expect(text.folder.line(null, 'runner-1')).toBe('Looking…')
    expect(text.folder.line('failed', 'runner-1')).toBe('Couldn’t look on runner-1 just now')
    expect(text.folder.line(1, 'runner-1')).toBe('1 repository found on runner-1')
    expect(text.folder.line(3, 'runner-1')).toBe('3 repositories found on runner-1')
  })

  it('says how many tasks an update stops, and asks about them in the singular and the plural', () => {
    expect(text.update.busy(1, 'runner-1')).toBe('1 task is running on runner-1. They stop while it restarts.')
    expect(text.update.busy(2, 'runner-1')).toBe('2 tasks are running on runner-1. They stop while it restarts.')
    expect(text.update.stop(1)).toBe('Stop the running task?')
    expect(text.update.stop(2)).toBe('Stop 2 running tasks?')
  })

  it('says what moving the workspace’s data to a new format takes, with none, one or several tasks running', () => {
    expect(text.update.moves.line('runner-1', '0.3.1', 0)).toBe(
      'Its data moves to a new format, with a snapshot kept. runner-1 can’t go back to 0.3.1 after.',
    )
    expect(text.update.moves.line('runner-1', '0.3.1', 1)).toBe(
      'Its data moves to a new format, with a snapshot kept. Its running task stops, and it can’t go back to 0.3.1.',
    )
    expect(text.update.moves.line('runner-1', '0.3.1', 3)).toBe(
      'Its data moves to a new format, with a snapshot kept. Its 3 tasks stop, and it can’t go back to 0.3.1.',
    )
  })

  it('says where the update command comes from, for a workspace set up in its own way or one it can’t tell', () => {
    expect(text.updateUnsure('runner-1', 'custom')).toBe(
      'That’s the launcher this window connects with. If it runs runner-1 from a source checkout, pull and rebuild there instead.',
    )
    expect(text.updateUnsure('runner-1', 'unknown')).toBe(
      'That’s for a workspace Althar installed. If you set runner-1 up another way, update it that way.',
    )
  })

  it('asks an older workspace for the update its release brings, or says none is out yet', () => {
    const update = { command: 'launcher update' }
    expect(olderLine(text, 'runner-1', { ...update, release: 'unreleased' })).toBe(
      'runner-1 runs an Althar host from before projects could be made from here.',
    )
    expect(olderLine(text, 'runner-1', update)).toBe(
      'runner-1 runs an older Althar. Once it’s updated, you can bring it projects from here.',
    )
  })
})
