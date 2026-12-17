import { useQuery } from '@tanstack/react-query'
import { createRoute, useNavigate } from '@tanstack/react-router'

import type { Machine } from '@althar/contracts'

import { boardSnapshotOf } from '../../data/boards'
import { held, keys, readFirst, reads } from '../../data/reads'
import { useServices } from '../../data/Services'
import { rootRoute } from '../../root'
import { chatsIn, useChatsKept } from '../../shared/computers/chatPlace'
import { WorkspacePending } from '../../shared/window/Pending'
import { useAccountSignIn } from '../accounts/useAccountSignIn'
import { useShown } from '../tabs/kept'
import { StartView } from './StartView'
import { useStart } from './useStart'
import { useWelcoming } from './welcome'

/** What the home's address asks of it: the chat it has open, by its task. */
export interface HomeSearch {
  readonly chat?: string
}

/** What an address asks the home to open on, of what it says. */
const homeSearchOf = (search: Record<string, unknown>): HomeSearch =>
  typeof search.chat === 'string' && search.chat !== '' ? { chat: search.chat } : {}

/**
 * The home on show: its screen is the window's own, kept while the person is
 * elsewhere and shown again as they come back (`KeptScreens`), as they left it,
 * with the chat its address has open.
 */
function ShownHome() {
  const { chat } = startRoute.useSearch()
  useShown(chat === undefined ? { kind: 'home' } : { kind: 'home', chat })
  return null
}

/** The first screen, before there is any project or chat, or while the runtime doesn't answer: the welcome. */
function First() {
  const navigate = useNavigate()
  const start = useStart()
  const accounts = useAccountSignIn(start)
  return (
    <StartView
      model={start}
      accounts={accounts}
      onProject={(projectId) => void navigate({ to: '/projects/$projectId', params: { projectId } })}
      onNew={() => void navigate({ to: '/new' })}
      home={() => <ShownHome />}
    />
  )
}

function Start() {
  const { client } = useServices()
  const projects = useQuery(reads(client).projects()).data?.projects
  // With no project, the person's chats with no project still have the home: the last project removed takes none of them.
  const chats = useChatsKept()
  // The welcome stays on show over the project made on its way, until its last step opens it.
  const welcoming = useWelcoming()
  return projects !== undefined && (projects.length > 0 || chats) && !welcoming ? <ShownHome /> : <First />
}

/** Where the window starts: the first screen with no project or chat yet, the home once there is one. */
export const startRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: '/',
  component: Start,
  pendingComponent: WorkspacePending,
  validateSearch: homeSearchOf,
  // The projects, on the person's own computer their chats with no project, and, once there is either, the home, with the chats
  // at its side. Agents fill in afterwards. Only what the window has never read waits: a home the person has been on shows at
  // once, and what changed since is read behind it.
  loader: ({ context: { client, cache, synced } }) => {
    const read = reads(client)
    const chats = read.allows('GetMachine')
      ? held(cache, read.machine())
          .then(() => {
            const place = cache.getQueryData<Machine>(keys.machine)?.chats?.projectId
            if (place === undefined) return false
            return Promise.all([
              synced.opening({ of: 'open', projectId: place }),
              synced.opening({ of: 'settled', projectId: place }),
              ...(read.allows('GetPins') ? [held(cache, read.pins(place))] : []),
            ]).then(() => chatsIn(boardSnapshotOf(synced.screens.board(place).getSnapshot())?.tasks ?? []))
          })
          .catch(() => false)
      : Promise.resolve(false)
    return readFirst(
      Promise.all([held(cache, read.projects()), chats]).then(([, kept]) => {
        if ((cache.getQueryData(read.projects().queryKey)?.projects.length ?? 0) === 0 && !kept) return
        return held(cache, read.home())
      }),
    )
  },
})
