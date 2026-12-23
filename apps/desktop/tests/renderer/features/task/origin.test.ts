import { describe, expect, it } from 'vitest'

import { Room } from '@althar/ui/foundations'

import type { Client } from '../../../../src/renderer/data/client'
import { originStoreOf } from '../../../../src/renderer/features/task/origin'

describe('where a task was opened from', () => {
  it('is the workspace or the project it was opened from; a tab’s switch to it keeps that, and a task opened from it inherits it', () => {
    const store = originStoreOf({} as Client)
    // With the view it was on, and the automation open there.
    store.went('/projects/p1', '/threads/th1', { room: Room.Automations, automation: 'auto1' })
    const there = { kind: 'project', projectId: 'p1', room: Room.Automations, automation: 'auto1' }
    expect(store.of('th1')).toEqual(there)
    // Its project's tab opens on it from the workspace: a switch of tab, not an opening.
    store.byTab('th1')
    store.went('/', '/threads/th1')
    expect(store.of('th1')).toEqual(there)
    // Opened from the home's Needs you, it goes back there.
    store.went('/', '/threads/th1')
    expect(store.of('th1')).toEqual({ kind: 'home' })
    // A task opened from it goes back where it would.
    store.went('/threads/th1', '/threads/th2')
    expect(store.of('th2')).toEqual({ kind: 'home' })
    // Opened over the settings, nothing says where: its own project, then.
    store.went('/settings/agents', '/threads/th2')
    expect(store.of('th2')).toBeNull()
    // Places that aren't a task's change nothing.
    store.went('/threads/th1', '/projects/p2')
    expect(store.of('th1')).toEqual({ kind: 'home' })
  })
})
