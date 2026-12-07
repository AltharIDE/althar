import { act, renderHook, waitFor } from '@testing-library/react'
import type { ReactNode } from 'react'
import { describe, expect, it } from 'vitest'

import type { TaskFolders } from '../../../../../src/main/preferences/appPreferences'
import { ServicesProvider, type TaskFoldersHost } from '../../../../../src/renderer/data/Services'
import { useTaskFolderPlace } from '../../../../../src/renderer/features/settings/computer/useTaskFolderPlace'
import { fakeClient, fakeHost } from '../../../../fixtures'
import { servicesFor } from '../../../../render'

/* Where new tasks' folders go, as Settings keeps it: an answer that is out of date by the time it comes never puts the old place back. */

const GB = 1024 ** 3

const chosen: TaskFolders = {
  folder: '/Volumes/SSD/Althar',
  shown: '/Volumes/SSD/Althar',
  crumbs: ['SSD', 'Althar'],
  inUse: '/Volumes/SSD/Althar',
  defaultFolder: '~/Althar',
  defaultCrumbs: ['Home', 'Althar'],
  from: 'setting',
  problem: null,
  disk: { free: 600 * GB, total: 1000 * GB },
  earlier: [],
}
const atDefault: TaskFolders = {
  ...chosen,
  folder: '~/Althar',
  shown: '~/Althar',
  crumbs: ['Home', 'Althar'],
  inUse: '~/Althar',
  from: 'default',
}

/** A promise the test settles when it likes, as main answering late. */
const later = <T,>() => {
  let settle: (value: T) => void = () => {}
  const promise = new Promise<T>((resolve) => (settle = resolve))
  return { promise, settle }
}

const hostWith = (folders: TaskFoldersHost) => fakeHost({ taskFolders: folders })

const render = (folders: TaskFoldersHost) => {
  const services = servicesFor(fakeClient().client, hostWith(folders))
  const wrapper = ({ children }: { children: ReactNode }) => <ServicesProvider value={services}>{children}</ServicesProvider>
  return renderHook(() => useTaskFolderPlace(), { wrapper })
}

describe('where task folders go, as Settings keeps it', () => {
  it('shows the default at once, and a read begun before it that ends after it doesn’t put the old place back', async () => {
    const reads = [later<TaskFolders>(), later<TaskFolders>()]
    let read = 0
    const saved = later<TaskFolders>()
    const { result } = render({
      read: () => reads[Math.min(read++, 1)]?.promise ?? Promise.resolve(chosen),
      choose: () => Promise.resolve(null),
      useDefault: () => saved.promise,
      show: () => Promise.resolve(),
    })
    await act(async () => reads[0]?.settle(chosen))
    await waitFor(() => expect(result.current?.state?.from).toBe('setting'))

    // The window comes back to the front: a read begins, and main is slow to answer it.
    act(() => {
      window.dispatchEvent(new Event('focus'))
    })
    act(() => result.current?.useDefault())
    expect(result.current?.state).toMatchObject({ from: 'default', crumbs: ['Home', 'Althar'] })
    await act(async () => saved.settle(atDefault))
    // The read answers last, with the place as it was before the change: dropped.
    await act(async () => reads[1]?.settle(chosen))
    expect(result.current?.state).toMatchObject({ from: 'default', shown: '~/Althar' })
  })

  it('puts the place back, with a line, where going back to the default fails', async () => {
    const { result } = render({
      read: () => Promise.resolve(chosen),
      choose: () => Promise.resolve(null),
      useDefault: () => Promise.reject(new Error('The disk is read-only.')),
      show: () => Promise.resolve(),
    })
    await waitFor(() => expect(result.current?.state?.from).toBe('setting'))
    await act(async () => result.current?.useDefault())
    await waitFor(() => expect(result.current?.error).toBe('Couldn’t go back to ~/Althar: The disk is read-only.'))
    expect(result.current?.state?.from).toBe('setting')
  })

  it('says why a pick was refused, and keeps the place as it was', async () => {
    const { result } = render({
      read: () => Promise.resolve(chosen),
      choose: () => Promise.resolve({ refused: 'That folder is in a git repository. Choose one outside it.' }),
      useDefault: () => Promise.resolve(atDefault),
      show: () => Promise.resolve(),
    })
    await waitFor(() => expect(result.current?.state?.from).toBe('setting'))
    await act(async () => result.current?.choose())
    await waitFor(() => expect(result.current?.error).toContain('git repository'))
    expect(result.current?.state?.shown).toBe('/Volumes/SSD/Althar')
  })
})
