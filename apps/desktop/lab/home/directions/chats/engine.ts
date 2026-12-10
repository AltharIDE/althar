import { useSyncExternalStore } from 'react'
import type { QueryClient } from '@tanstack/react-query'

import type { ThreadItem, ThreadSnapshot } from '@althar/contracts'

import type { Client } from '../../../../src/renderer/data/client'
import { keys } from '../../../../src/renderer/data/reads'
import { items, snapshot } from '../../../../tests/fixtures'

/*
 * A–C's chats: on This Mac, bound to no project, and meant to be thrown away. Each is a task on Scratch as an aside
 * is, its thread drawn by the window's real conversation (TaskView); here the lab is its runtime. What the person
 * writes is answered by a few scripts, picked by its words (free up disk space, what holds a port, why the Mac is slow),
 * each streaming its commands and then its answer, as an agent's turn would.
 */

const MIN = 60_000
const NOW = Date.now()
const at = (minutes: number) => new Date(NOW - minutes * MIN).toISOString()

export interface Chat {
  readonly taskId: string
  readonly threadId: string
  readonly title: string
  readonly items: ReadonlyArray<ThreadItem>
  /** Its agent is at it now. */
  readonly running: boolean
  /** When it was last said to. */
  readonly latestAt: string
  readonly agentId: string
  /** Made a task in a project: it left This Mac's chats. */
  readonly movedTo?: string
  /** A picture stands beside it (I), so its answers are short. */
  readonly brief?: boolean
}

/** How long a chat stays once nothing more is said in it. */
export const KEEP_DAYS = 7

let sequence = 1000
const stamp = (item: ThreadItem, when: string): ThreadItem => {
  sequence += 1
  return { ...item, id: `ci${sequence}`, sequence, createdAt: when } as ThreadItem
}

const shell = (command: string, output: string, status: 'completed' | 'in_progress' = 'completed'): ThreadItem =>
  items.tool({
    title: `Run ${command}`,
    toolKind: 'execute',
    status,
    command,
    output: status === 'completed' ? ({ text: output, dropped: 0 } as never) : null,
    exit: status === 'completed' ? 0 : null,
  })

/** One step of a script: what it adds, after how long. A command shows running first, then done. */
type Beat = { readonly wait: number; readonly item: () => ThreadItem; readonly running?: boolean }

const run = (command: string, output: string, wait = 900): ReadonlyArray<Beat> => [
  { wait: 350, item: () => shell(command, '', 'in_progress'), running: true },
  { wait, item: () => shell(command, output) },
]

const DISK: ReadonlyArray<Beat> = [
  { wait: 700, item: () => items.thinks('The whole disk first, then the usual heavy folders on a developer’s Mac.') },
  ...run('df -h /', 'Filesystem      Size   Used  Avail Capacity  Mounted on\n/dev/disk3s1s1  926Gi  871Gi   55Gi    95%    /'),
  ...run(
    'du -sh ~/Library/Developer/Xcode/DerivedData ~/Library/Developer/CoreSimulator ~/Library/Containers/com.docker.docker ~/Library/Caches',
    ' 41G\t/Users/balazs/Library/Developer/Xcode/DerivedData\n 22G\t/Users/balazs/Library/Developer/CoreSimulator\n 18G\t/Users/balazs/Library/Containers/com.docker.docker\n7.1G\t/Users/balazs/Library/Caches',
    1300,
  ),
  ...run(
    'find ~/Projects -name node_modules -type d -prune -mtime +60 | xargs du -sh | sort -rh',
    '3.2G\t/Users/balazs/Projects/legacy-billing/node_modules\n2.4G\t/Users/balazs/Projects/site-2024/node_modules\n1.9G\t/Users/balazs/Projects/dotfiles/node_modules\n…',
    1100,
  ),
  ...run('althar worktrees --settled', '31 worktrees of settled tasks, 12G (their branches are kept)', 800),
  {
    wait: 900,
    item: () =>
      items.says(
        [
          'Your disk is **95% full**: 55 GB free of 926 GB. What can go, biggest first:',
          '',
          '| What | Size | Safe to clear |',
          '| --- | ---: | --- |',
          '| Xcode’s DerivedData | 41 GB | Yes, Xcode builds it again |',
          '| Simulators no Xcode uses | 22 GB | Yes |',
          '| Docker’s disk | 18 GB | Only if you don’t need its volumes |',
          '| Worktrees of 31 settled tasks | 12 GB | Yes, their branches stay |',
          '| `node_modules` untouched for 60 days | 9 GB | Yes, an install brings them back |',
          '',
          'The first, second and fourth free **75 GB** and lose nothing. Clear those?',
        ].join('\n'),
      ),
  },
]

/** The same, where a picture of the disk stands beside the chat (I): the words say only what to decide. */
const DISK_BRIEF: ReadonlyArray<Beat> = [
  ...DISK.slice(0, -1),
  {
    wait: 900,
    item: () =>
      items.says(
        'Your disk is **95% full**, with 55 GB free. Five things can go, and three of them lose nothing: Xcode’s DerivedData, unused simulators and the worktrees of settled tasks, **75 GB** together. Clear those?',
      ),
  },
]

const DISK_YES: ReadonlyArray<Beat> = [
  ...run('rm -rf ~/Library/Developer/Xcode/DerivedData', '', 1200),
  ...run('xcrun simctl delete unavailable', '', 1400),
  ...run('althar worktrees --settled --remove', 'Removed 31 worktrees (12G).', 1000),
  ...run('df -h /', 'Filesystem      Size   Used  Avail Capacity  Mounted on\n/dev/disk3s1s1  926Gi  796Gi  130Gi    86%    /', 700),
  { wait: 700, item: () => items.says('Done: **130 GB free** now, up from 55. Docker and the old `node_modules` are as they were.') },
]

const PORT: ReadonlyArray<Beat> = [
  ...run(
    'lsof -nP -iTCP:6196 -sTCP:LISTEN',
    'COMMAND   PID   USER   FD   TYPE  NODE NAME\nnode    48121 balazs   23u  IPv4  TCP 127.0.0.1:6196 (LISTEN)',
  ),
  ...run('ps -o etime=,command= -p 48121', '02:14:07 node ../../node_modules/.bin/vp dev --config lab/chrome/vite.config.ts'),
  {
    wait: 800,
    item: () =>
      items.says(
        'Port 6196 is the **Chrome and settings lab**, which althar’s task *Prototype: window chrome, coordinator bar, settings* started two hours ago. It’s still in use there. Stop it anyway?',
      ),
  },
]

const SLOW: ReadonlyArray<Beat> = [
  ...run(
    'top -l 2 -o cpu -n 5 -stats command,cpu,mem',
    'COMMAND          %CPU  MEM\nmds_stores       212.4 1.1G\nnode             148.0 2.3G\nclaude           61.2  890M\nWindowServer     38.5  640M\nAlthar Helper    12.1  410M',
    1400,
  ),
  ...run('mdutil -s ~/Charrette', '/Users/balazs/Charrette:\n\tIndexing enabled.', 700),
  {
    wait: 800,
    item: () =>
      items.says(
        [
          'Mostly **Spotlight** (`mds_stores`, 212% CPU): it’s indexing `~/Charrette`, where Althar keeps 38 worktrees, so every task’s install sets it off again. Then a dev server (`node`, 148%) and Claude Code itself.',
          '',
          'Leaving `~/Charrette` out of Spotlight would stop most of it, and nothing you search for lives there. Do that?',
        ].join('\n'),
      ),
  },
]

const SLOW_YES: ReadonlyArray<Beat> = [
  ...run('touch ~/Charrette/.metadata_never_index', '', 600),
  ...run('mdutil -E ~/Charrette', '/Users/balazs/Charrette:\n\tIndexing disabled.', 900),
  ...run(
    'top -l 2 -o cpu -n 4 -stats command,cpu,mem',
    'COMMAND          %CPU  MEM\nnode             141.2 2.3G\nclaude           58.0  890M\nWindowServer     31.9  640M\nAlthar Helper    11.4  410M',
    1300,
  ),
  {
    wait: 700,
    item: () =>
      items.says(
        'Spotlight leaves `~/Charrette` alone now, and `mds_stores` has stopped. What’s left is the dev server and Claude Code, as expected.',
      ),
  },
]

const ELSE: ReadonlyArray<Beat> = [
  {
    wait: 900,
    item: () =>
      items.says(
        'This is the lab: only a few asks are scripted here. Try *what space can we free up?*, *what’s on port 6196?* or *why is my Mac slow?*',
      ),
  },
]

/** The script for what the person said, given what was said before in the chat. */
const scriptFor = (said: string, before: ReadonlyArray<ThreadItem>, brief = false): ReadonlyArray<Beat> => {
  const words = said.toLowerCase()
  const earlier = before.map((item) => (item.kind === 'user_message' ? item.content.text.toLowerCase() : '')).join(' ')
  if (/^(yes|yeah|yep|go|do it|please|clear|ok|leave)/.test(words) && /space|disk|free/.test(earlier)) return DISK_YES
  if (/^(yes|yeah|yep|go|do it|please|ok|leave)/.test(words) && /slow|cpu|fan|hot/.test(earlier)) return SLOW_YES
  if (/space|disk|free up|storage|room/.test(words)) return brief ? DISK_BRIEF : DISK
  if (/port|localhost|listen/.test(words)) return PORT
  if (/slow|cpu|fan|hot|memory|sluggish/.test(words)) return SLOW
  return ELSE
}

/** A chat's title, from what the person first said. */
export const titleOf = (said: string) => {
  const words = said.toLowerCase()
  if (/space|disk|free up|storage/.test(words)) return 'Free up disk space'
  if (/port/.test(words)) return 'What’s on port 6196'
  if (/slow|cpu|fan/.test(words)) return 'Why the Mac is slow'
  const plain = said.trim().replace(/[.?!]+$/, '')
  return plain.length > 42 ? `${plain.slice(0, 40).trimEnd()}…` : plain.charAt(0).toUpperCase() + plain.slice(1)
}

/** The chats already on This Mac: from yesterday and earlier this week. */
const seeded = (): Chat[] => {
  const made = (taskId: string, title: string, minutes: number, script: ReadonlyArray<ThreadItem>, agentId = 'claude-code'): Chat => ({
    taskId,
    threadId: `th_${taskId}`,
    title,
    items: script.map((item, index) => stamp(item, at(minutes - index * 0.2))),
    running: false,
    latestAt: at(minutes),
    agentId,
  })
  return [
    made('chat_port', 'What’s on port 6196', 26 * 60, [
      items.you('what’s holding port 6196?'),
      ...PORT.filter((b) => !b.running).map((b) => b.item()),
    ]),
    made(
      'chat_shots',
      'Rename my screenshots by date',
      2 * 1440 + 300,
      [
        items.you('rename the screenshots on my desktop so they sort by date, and put them in a folder'),
        shell('ls ~/Desktop | grep -c "^Screenshot"', '23'),
        shell(
          'for f in ~/Desktop/Screenshot*.png; do mv "$f" ~/Desktop/Screenshots/"$(stat -f %Sm -t "%Y-%m-%d %H.%M.%S" "$f").png"; done',
          '',
        ),
        items.says(
          'Moved 23 screenshots into `~/Desktop/Screenshots`, each named by when it was taken: `2026-12-07 14.02.11.png` and so on.',
        ),
      ],
      'codex',
    ),
    made('chat_brew', 'Outdated brew packages', 4 * 1440 + 100, [
      items.you('which brew packages are outdated, and is any of them a security fix?'),
      shell('brew outdated --verbose', 'git (2.47.0) < 2.47.1\nopenssl@3 (3.4.0) < 3.4.1\nffmpeg (7.1) < 7.1.1\nnode (23.3.0) < 23.4.0'),
      items.says(
        'Four. **openssl@3 3.4.1** and **git 2.47.1** are security releases; `ffmpeg` and `node` are fixes. `brew upgrade openssl@3 git` takes the two that matter.',
      ),
    ]),
  ]
}

let chats: ReadonlyArray<Chat> = seeded()
const listeners = new Set<() => void>()
let cache: QueryClient | null = null
let made = 0

const changed = (threadId?: string) => {
  for (const listener of listeners) listener()
  if (threadId !== undefined && cache !== null) void cache.invalidateQueries({ queryKey: keys.thread(threadId) })
}

const update = (threadId: string, change: (chat: Chat) => Chat) => {
  chats = chats.map((chat) => (chat.threadId === threadId ? change(chat) : chat))
  changed(threadId)
}

/** Plays a script into a chat: each beat after the last, a command running replaced by itself done. */
const play = (threadId: string, beats: ReadonlyArray<Beat>) => {
  update(threadId, (chat) => ({ ...chat, running: true }))
  let wait = 0
  // The command shown running, which the next beat replaces with itself done.
  let running: ThreadItem | null = null
  beats.forEach((beat, index) => {
    wait += beat.wait
    window.setTimeout(() => {
      const now = new Date().toISOString()
      update(threadId, (chat) => {
        const fresh = stamp(beat.item(), now)
        const was = running
        const item = was === null ? fresh : ({ ...fresh, id: was.id, sequence: was.sequence, createdAt: was.createdAt } as ThreadItem)
        running = beat.running === true ? item : null
        const list = was === null ? [...chat.items, item] : chat.items.map((one) => (one.id === was.id ? item : one))
        return { ...chat, items: list, running: index < beats.length - 1, latestAt: now }
      })
    }, wait)
  })
}

export const chatStore = {
  list: () => chats,
  /** This Mac's chats: those not made a task, the latest exchange first. */
  open: () => [...chats].filter((chat) => chat.movedTo === undefined).sort((a, b) => b.latestAt.localeCompare(a.latestAt)),
  get: (threadId: string) => chats.find((chat) => chat.threadId === threadId),
  bind: (queries: QueryClient) => {
    cache = queries
  },
  /** A new chat, with what the person first said, answered at once. */
  start: (said: string, agentId = 'claude-code', brief = false): Chat => {
    made += 1
    const taskId = `chat_new${made}`
    const chat: Chat = {
      taskId,
      threadId: `th_${taskId}`,
      title: titleOf(said),
      items: [stamp(items.you(said), new Date().toISOString())],
      running: true,
      latestAt: new Date().toISOString(),
      agentId,
      brief,
    }
    chats = [chat, ...chats]
    changed(chat.threadId)
    play(chat.threadId, scriptFor(said, [], brief))
    return chat
  },
  send: (threadId: string, said: string) => {
    const chat = chatStore.get(threadId)
    if (chat === undefined) return
    update(threadId, (one) => ({
      ...one,
      items: [...one.items, stamp(items.you(said), new Date().toISOString())],
      latestAt: new Date().toISOString(),
    }))
    play(threadId, scriptFor(said, chat.items))
  },
  /** Thrown away now: gone from the chats (⌘K would still find it). */
  clear: (threadId: string) => {
    chats = chats.filter((chat) => chat.threadId !== threadId)
    changed()
  },
  /** Made a task in a project: it leaves This Mac's chats for that project's board. */
  move: (threadId: string, projectName: string) => update(threadId, (chat) => ({ ...chat, movedTo: projectName })),
  subscribe: (listener: () => void) => {
    listeners.add(listener)
    return () => listeners.delete(listener)
  },
}

export const useChats = () => useSyncExternalStore(chatStore.subscribe, chatStore.list)

/** A chat's thread, as the runtime would give it: an aside on This Mac, its agent at it or done. */
export const chatThread = (chat: Chat): ThreadSnapshot => {
  const base = snapshot()
  return snapshot({
    threadId: chat.threadId,
    cursor: sequence,
    project: { id: 'p_this_mac', name: 'This Mac' },
    task: {
      ...base.task,
      id: chat.taskId,
      title: chat.title,
      slug: chat.taskId,
      branch: null,
      worktree: '/Users/balazs',
      phase: chat.running ? 'running' : 'ready',
      scratch: true,
      actions: ['stop'],
      startedAt: chat.items[0]?.createdAt ?? null,
    } as ThreadSnapshot['task'],
    session: {
      ...base.session!,
      agentId: chat.agentId,
      agentName: chat.agentId === 'codex' ? 'Codex' : 'Claude Code',
      model: chat.agentId === 'codex' ? 'gpt-6.2-sol' : 'opus',
      turnRunning: chat.running,
      turnStartedAt: chat.running ? chat.latestAt : null,
      held: false,
    },
    items: chat.items,
  })
}

/** The fake runtime, answering for the chats' threads and passing the rest on. */
export const chatClient = (base: Client): Client =>
  new Proxy(base, {
    get(target, name, receiver) {
      if (name === 'getThread')
        return async (input: { threadId: string }) => {
          const chat = chatStore.get(input.threadId)
          return chat === undefined ? target.getThread(input as never) : chatThread(chat)
        }
      if (name === 'send')
        return async (input: { threadId: string; body: string }) => {
          if (chatStore.get(input.threadId) === undefined) return target.send(input as never)
          chatStore.send(input.threadId, input.body)
        }
      if (name === 'interrupt')
        return async (input: { threadId: string }) => {
          if (chatStore.get(input.threadId) === undefined) return target.interrupt(input as never)
          update(input.threadId, (chat) => ({ ...chat, running: false }))
        }
      return Reflect.get(target, name, receiver)
    },
  })

/*
 * E's other way: what the person writes on the home to a project goes to its coordinator's conversation, which answers
 * that it's planning it, as a coordinator does.
 */
const told = new Map<string, ReadonlyArray<ThreadItem>>()

export const coordinatorItems = (projectId: string): ReadonlyArray<ThreadItem> => told.get(projectId) ?? []

export const tellCoordinator = (projectId: string, said: string) => {
  const now = new Date().toISOString()
  told.set(projectId, [...coordinatorItems(projectId), stamp(items.you(said), now)])
  void cache?.invalidateQueries({ queryKey: keys.coordinator(projectId) })
  window.setTimeout(() => {
    const title = said.trim().replace(/[.?!]+$/, '')
    const plain = title.charAt(0).toUpperCase() + title.slice(1)
    told.set(projectId, [
      ...coordinatorItems(projectId),
      stamp(
        items.says(`Planning it as a task: **${plain}**. Its plan shows here in a moment, for you to hold or let start.`),
        new Date().toISOString(),
      ),
    ])
    void cache?.invalidateQueries({ queryKey: keys.coordinator(projectId) })
  }, 1400)
}
