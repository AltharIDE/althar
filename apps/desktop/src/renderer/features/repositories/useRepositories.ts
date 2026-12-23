import { useQuery } from '@tanstack/react-query'
import { useCallback, useRef, useState } from 'react'

import type { ChangeTarget, ProjectRepository } from '@althar/contracts'
import { under } from '@althar/ui/setup'
import { words } from '@althar/words'

import { messageOf } from '../../data/client'
import { keys, reads } from '../../data/reads'
import { useServices } from '../../data/Services'
import { device } from '../../shared/words/device'
import { shortFolder } from '../../shared/words/folders'
import type { CloneChoice } from '../../shared/repositories/hostRepositories'

/*
 * A project's repositories screen's view model: its repositories as this
 * Mac has them, where each one's work goes, and each change kept at once. A
 * pull request target shows at once and is put right if the
 * runtime says no. A folder picked or dropped is read first, so the page
 * shows what is being added while it is; adding and leaving out read the
 * repositories, and the projects, again, so the tabs and the home have them
 * before the change feed is heard. A repository cloned shows the same way,
 * waiting where it goes while it is cloned, and joins them once it is.
 */

/** A folder being added, as the page shows it while it is read. */
export interface ReadingFolder {
  readonly id: string
  readonly name: string
  /** Where it is, as the person knows the place: ~/code/kestrel-infra. */
  readonly where: string
}

/** A folder a repository is cloned into, and where it is, as the person knows the place. */
export interface ClonePlace {
  readonly grant: string
  readonly where: string
}

/** Where a repository chosen comes from: cloned into a place, or a checkout of it on this computer, by its grant. */
export type CloneTo = ClonePlace | { readonly checkout: string; readonly where: string }

export interface RepositoriesModel {
  /** The project's id, for what puts one of its repositories on a host. */
  readonly projectId: string | null
  readonly project: string | null
  /** Where its tasks' worktrees are, as the person knows the place; null before it has had a task. */
  readonly worktrees: string | null
  readonly repositories: ReadonlyArray<ProjectRepository> | null
  /** The repositories in a folder being added, until they are. */
  readonly reading: ReadonlyArray<ReadingFolder>
  /** A folder is being added. */
  readonly adding: boolean
  readonly error: string | null
  readonly setTarget: (repositoryId: string, target: ChangeTarget) => void
  readonly leaveOut: (repositoryId: string) => Promise<void>
  /** Adds the repository a fork was forked from as a remote of its clone. */
  readonly addParentRemote: (repositoryId: string) => Promise<void>
  /** Asks for a folder, and adds the repositories at it. */
  readonly add: () => Promise<void>
  /** Adds the repositories at each folder dropped on the page. */
  readonly addDropped: (files: ReadonlyArray<File>) => Promise<void>
  /** Clones a repository into the place given and adds it, or adds the checkout of it found on this computer. */
  readonly clone: (choice: CloneChoice, to: CloneTo) => Promise<void>
}

export const useRepositories = (projectId: string): RepositoriesModel => {
  const { client, cache, host } = useServices()
  const read = reads(client)
  const listed = useQuery(read.repositories(projectId))
  const summary = useQuery(read.projects()).data?.projects.find((each) => each.id === projectId)
  const [failed, setError] = useState<string | null>(null)
  const [reading, setReading] = useState<ReadonlyArray<ReadingFolder>>([])
  // Folders still to add, one after another: the page is adding while any are.
  const [waiting, setWaiting] = useState(0)
  const queue = useRef<Promise<void>>(Promise.resolve())
  const error = failed ?? (listed.error === null ? null : messageOf(listed.error))
  const key = keys.repositories(projectId)
  const worktrees = summary?.worktrees ?? null

  /** Reads what the change touched again: the repositories, and the projects, which name them. */
  const again = useCallback(
    () => Promise.all([cache.refetchQueries({ queryKey: key }), cache.refetchQueries({ queryKey: keys.projects })]),
    [cache, key],
  )

  /** Shows a change to one repository at once, keeps it, and reads them again either way. */
  const change = useCallback(
    (repositoryId: string, set: { readonly target?: ChangeTarget }) => {
      setError(null)
      cache.setQueryData<ReadonlyArray<ProjectRepository>>(key, (now) =>
        now?.map((repository) =>
          repository.id !== repositoryId
            ? repository
            : {
                ...repository,
                ...(set.target === undefined || repository.fork === null ? {} : { fork: { ...repository.fork, target: set.target } }),
              },
        ),
      )
      client
        .setRepository({
          projectId,
          repositoryId,
          ...(set.target === undefined ? {} : { changeTarget: set.target }),
        })
        .catch((failure: unknown) => setError(messageOf(failure)))
        .finally(() => void again())
    },
    [cache, client, key, projectId, again],
  )

  const doing = useCallback(
    async (action: () => Promise<void>) => {
      setError(null)
      try {
        await action()
      } catch (failure) {
        setError(messageOf(failure))
      }
      await again()
    },
    [again],
  )

  /**
   * Adds what `work` brings, one at a time, in the order they came, so none
   * clears what another shows: the page is adding while any wait.
   */
  const queued = useCallback(
    (work: () => Promise<void>): Promise<void> => {
      setWaiting((now) => now + 1)
      const added = queue.current
        .then(async () => {
          setError(null)
          try {
            await work()
          } catch (failure) {
            setError(messageOf(failure))
          }
          await again()
          setReading([])
        })
        .finally(() => setWaiting((now) => now - 1))
      queue.current = added
      return added
    },
    [again],
  )

  /**
   * Adds the repositories at a folder the person granted: read first, so
   * the page shows each one coming that the project doesn't have yet, until
   * the repositories are read again with them; folders picked or dropped
   * while one is added wait their turn. No grant, as when the picker is
   * cancelled, adds nothing; a drop that isn't a folder says so.
   */
  const addGranted = useCallback(
    (grant: string | null, name: string | null = null): Promise<void> => {
      if (grant === null) {
        // Only a folder on this Mac has one; something else dropped doesn't.
        if (name !== null) setError(words.app.connections.useRepositories.notFolder(name, device.this))
        return Promise.resolve()
      }
      return queued(async () => {
        const folder = await client.readFolder({ grant })
        const have = new Set((cache.getQueryData<ReadonlyArray<ProjectRepository>>(key) ?? []).map((repository) => repository.path))
        // Each comes whole, by its own name, as the runtime adds it: a folder inside one adds the repository it is in.
        setReading(
          folder.repositories
            .filter((repository) => !have.has(repository.path))
            .map((repository) => ({ id: repository.path, name: repository.name, where: shortFolder(repository.path) })),
        )
        await client.addRepositories({ projectId, grant })
      })
    },
    [client, cache, key, projectId, queued],
  )

  /**
   * Adds it as the panel said: from the checkout on this computer it was
   * found to be, or cloned into the place shown, waiting on the map where it
   * goes from the frame it is pressed until it joins them.
   */
  const clone = useCallback(
    (choice: CloneChoice, to: CloneTo): Promise<void> => {
      const name = choice.remote.split('/').at(-1) ?? choice.remote
      const shown = { id: `clone:${choice.id}`, name, where: 'checkout' in to ? to.where : under(to.where, name) }
      // Shown in the frame it is pressed: the queue shows it again as its turn comes.
      setReading((now) => [...now, shown])
      return queued(async () => {
        setReading([shown])
        if ('checkout' in to) {
          await client.addRepositories({ projectId, grant: to.checkout })
          return
        }
        const cloned = await client.cloneRepository({ grant: to.grant, from: choice.from })
        // An empty repository clones too, with no commit to branch from: it gets its first, as a folder with no commit does.
        await client.prepareFolder({ grant: cloned.grant, path: cloned.path })
        await client.addRepositories({ projectId, grant: cloned.grant })
      })
    },
    [client, projectId, queued],
  )

  return {
    projectId,
    project: summary?.name ?? null,
    worktrees: worktrees === null ? null : shortFolder(worktrees),
    repositories: listed.data ?? null,
    reading,
    adding: waiting > 0,
    error,
    setTarget: (repositoryId, target) => change(repositoryId, { target }),
    leaveOut: (repositoryId) => {
      // Gone at once; they are read again either way, so one the runtime kept comes back, saying why.
      cache.setQueryData<ReadonlyArray<ProjectRepository>>(key, (now) => now?.filter((repository) => repository.id !== repositoryId))
      return doing(() => client.leaveOutRepository({ projectId, repositoryId }))
    },
    // oxlint-disable-next-line althar/press-at-once -- Not instant yet: the remote is added once the runtime has it and they are read again.
    addParentRemote: (repositoryId) => doing(() => client.addParentRemote({ projectId, repositoryId })),
    // oxlint-disable-next-line althar/press-at-once -- The system's folder picker is what the press shows, at once; each repository in it shows coming as it is read.
    add: async () => addGranted(await host.pickFolder('project')),
    // oxlint-disable-next-line althar/press-at-once -- What was dropped is a folder only once the main process grants it; each repository in it shows coming as it is read.
    addDropped: async (files) => {
      for (const file of files) await addGranted(await host.grantDropped(file), file.name)
    },
    clone,
  }
}
