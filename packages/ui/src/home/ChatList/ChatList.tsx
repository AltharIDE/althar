import { useId, useRef } from 'react'

import { Icon } from '../../foundations/Icon/Icon'
import { cx } from '../../lib/dom/cx'
import type { RootProps } from '../../lib/dom/props'
import { ListMotion } from '../../lib/motion/ListMotion'
import { Caret, Disclosure, DisclosureTrigger, Fold } from '../../primitives/Fold/Fold'
import { Heading } from '../../primitives/Heading/Heading'
import { IconButton } from '../../primitives/IconButton/IconButton'
import { LiveDot } from '../../primitives/LiveDot/LiveDot'
import { VisuallyHidden } from '../../primitives/VisuallyHidden/VisuallyHidden'
import s from './ChatList.module.css'

/*
 * The person's chats on this computer, on no project, under the projects at
 * the home's side and drawn as their list's sibling: the same heading, the
 * same column for a glyph and the same edge for the words. A row is the
 * chat's title, cut short with its whole on hover, and at its end when it
 * was last said to, or a still dot while its agent is at it, violet when it
 * waits on the person. A pinned chat has the pin for its glyph; the order
 * is the consumer's (pinned first, then the latest). Hovered or focused, a
 * row shows Pin and Archive over its end. The chats put away fold into one
 * line at the end, and a note under them, quieter than the list until the
 * pointer or the focus is in it, says when a chat goes there by itself. A
 * chat pinned, unpinned or put away slides to where it goes, as a list
 * moves as a whole.
 */

export interface ChatListText {
  title: string
  /** The + beside the heading. */
  newChat: string
  pin: string
  unpin: string
  archive: string
  /** The fold of the chats put away, its count quiet beside it. */
  archived: string
  /** Under the list: when a chat is put away by itself. */
  note: string
  /** With no chat at all: what will be here, and how it gets here. */
  empty: string
  /** Read after a pinned chat's title. */
  pinned: string
  /** Read after a chat whose agent is at it. */
  live: string
  /** Read after a chat that waits on the person. */
  waiting: string
}

export const chatListText: ChatListText = {
  title: 'Chats',
  newChat: 'New chat',
  pin: 'Pin',
  unpin: 'Unpin',
  archive: 'Archive',
  archived: 'Archived',
  note: 'A chat quiet for a week is archived.',
  empty: 'Ask with no project picked, and the chat is kept here.',
  pinned: 'pinned',
  live: 'at work',
  waiting: 'needs you',
}

/** A chat, as its row is given it. */
export interface ChatListItem {
  id: string
  title: string
  /** When it was last said to, already worded: just now, 9 Dec. */
  when: string
  pinned?: boolean
  /** Its agent is at it: a still dot in place of when. */
  live?: boolean
  /** It waits on the person: the violet dot, in place of when. */
  waiting?: boolean
}

export type ChatListProps = RootProps<
  'section',
  {
    /** The chats not put away, in the order shown: the consumer's, pinned first, then the latest. */
    chats: readonly ChatListItem[]
    /** The chats put away, folded into a line at the end. */
    archived?: readonly ChatListItem[]
    /** The chat shown in the middle, by id: its row is the chosen one. */
    open?: string
    onOpen?: (id: string) => void
    /** The + beside the heading. Without it, none. */
    onNew?: () => void
    /** Pins a chat, or takes its pin off. Without it, no Pin on the rows. */
    onPin?: (id: string, pinned: boolean) => void
    /** Puts a chat away. Without it, no Archive on the rows. */
    onArchive?: (id: string) => void
    text?: Partial<ChatListText>
  }
>

/** What a row does. */
interface RowWays {
  onOpen?: ((id: string) => void) | undefined
  onPin?: ((id: string, pinned: boolean) => void) | undefined
  onArchive?: ((id: string) => void) | undefined
}

export function ChatList({ chats, archived = [], open, onOpen, onNew, onPin, onArchive, text, className, ...rest }: ChatListProps) {
  const t = { ...chatListText, ...text }
  const titleId = useId()
  const none = chats.length === 0 && archived.length === 0
  const lists = useRef<HTMLDivElement>(null)
  return (
    <section aria-labelledby={titleId} className={cx(s.list, className)} {...rest}>
      <header className={s.head}>
        <Heading level={2} id={titleId} className={s.title}>
          {t.title}
        </Heading>
        {onNew && <IconButton icon="plus" label={t.newChat} size="small" className={s.add} onClick={onNew} />}
      </header>
      {none ? (
        <p className={s.empty}>{t.empty}</p>
      ) : (
        <ListMotion within={lists} version={[...chats.map((chat) => chat.id), '', ...archived.map((chat) => chat.id)]}>
          <div ref={lists} className={s.lists}>
            {chats.length > 0 && (
              <ul className={s.rows}>
                {chats.map((chat) => (
                  <Row key={chat.id} chat={chat} current={chat.id === open} t={t} ways={{ onOpen, onPin, onArchive }} />
                ))}
              </ul>
            )}
            {archived.length > 0 && (
              <Disclosure className={s.archived} defaultOpen={archived.some((chat) => chat.id === open)}>
                <DisclosureTrigger>
                  <button type="button" className={s.archivedLine} aria-label={`${t.archived} ${archived.length}`}>
                    {t.archived}
                    <span className={s.count}>{archived.length}</span>
                    <Caret />
                  </button>
                </DisclosureTrigger>
                <Fold bleed={false}>
                  <ul className={s.rows}>
                    {archived.map((chat) => (
                      <Row key={chat.id} chat={chat} current={chat.id === open} t={t} ways={{ onOpen }} />
                    ))}
                  </ul>
                </Fold>
              </Disclosure>
            )}
          </div>
          <p className={s.note}>{t.note}</p>
        </ListMotion>
      )}
    </section>
  )
}

function Row({ chat, current, t, ways }: { chat: ChatListItem; current: boolean; t: ChatListText; ways: RowWays }) {
  const { onOpen, onPin, onArchive } = ways
  const pinned = chat.pinned === true
  const actions = onPin !== undefined || onArchive !== undefined
  const dot = chat.waiting === true || chat.live === true
  const state = [pinned && t.pinned, chat.waiting === true && t.waiting, chat.live === true && t.live].filter(Boolean).join(', ')
  // Read whole, as it is seen: its title, how it stands, and when, where no dot stands for it.
  const said = [chat.title, state, !dot && chat.when].filter(Boolean).join(', ')
  const body = (
    <>
      <span className={s.glyph}>
        <Icon name={pinned ? 'pin' : 'chat'} size={14} />
      </span>
      <span className={s.name} title={chat.title}>
        {chat.title}
      </span>
      {state !== '' && <VisuallyHidden>, {state}</VisuallyHidden>}
      <span className={s.end}>
        {chat.waiting === true ? <LiveDot signal /> : chat.live === true ? <LiveDot /> : <span className={s.when}>{chat.when}</span>}
      </span>
    </>
  )
  return (
    <li className={cx(s.item, actions && s.withActions)} data-move={chat.id}>
      {onOpen ? (
        <button
          type="button"
          className={s.row}
          aria-label={said}
          aria-current={current ? 'true' : undefined}
          onClick={() => onOpen(chat.id)}
        >
          {body}
        </button>
      ) : (
        <span className={s.row} aria-current={current ? 'true' : undefined}>
          {body}
        </span>
      )}
      {actions && (
        <span className={s.actions}>
          {onPin && (
            <IconButton
              icon={pinned ? 'unpin' : 'pin'}
              label={pinned ? t.unpin : t.pin}
              size="small"
              onClick={() => onPin(chat.id, !pinned)}
            />
          )}
          {onArchive && <IconButton icon="archive" label={t.archive} size="small" onClick={() => onArchive(chat.id)} />}
        </span>
      )}
    </li>
  )
}
