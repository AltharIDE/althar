import { useNavigate } from '@tanstack/react-router'
import { memo } from 'react'

import { Room } from '@althar/ui/foundations'

import { useSettingsWays } from '../settings/setting/open'
import { useStart } from '../start/useStart'
import { HomeView } from './HomeView'
import { useHome } from './useHome'

/**
 * The home's screen, kept while the person is elsewhere (`KeptScreens`), as they left it: scrolled where it was, and with the
 * chat it had open (`chat`, by its task), until that is let go (`onLeaveChat`).
 */
export const HomeScreen = memo(function HomeScreen({ chat, onLeaveChat }: { chat?: string | undefined; onLeaveChat: () => void }) {
  const navigate = useNavigate()
  const ways = useSettingsWays()
  return (
    <HomeView
      model={useHome()}
      start={useStart()}
      chat={chat}
      onOpenChat={(taskId) => void navigate({ to: '/', search: { chat: taskId } })}
      onBack={() => void navigate({ to: '/' })}
      onLeaveChat={onLeaveChat}
      onProject={(projectId) => void navigate({ to: '/projects/$projectId', params: { projectId } })}
      onTalk={(projectId) => void navigate({ to: '/projects/$projectId', params: { projectId }, search: { room: Room.Talk } })}
      onTask={(threadId) => void navigate({ to: '/threads/$threadId', params: { threadId } })}
      onSettings={(projectId) => void navigate({ to: '/projects/$projectId', params: { projectId }, search: { room: Room.Settings } })}
      onSignIn={ways.signIn}
    />
  )
})
