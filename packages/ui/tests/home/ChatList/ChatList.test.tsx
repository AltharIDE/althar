import { fireEvent, render, screen, within } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'

import { CHATS, CHATS_ARCHIVED } from '../../../src/fixtures/home/chats'
import { type ChatListItem, ChatList } from '../../../src/home/ChatList/ChatList'

/* The chats at the home's side: their order, what a row says, its actions, the chats put away, and none at all. */

const list = () => screen.getByRole('region', { name: 'Chats' })
/** The rows' titles, in the order shown. */
const titles = (within_: HTMLElement) => [...within_.querySelectorAll('li [title]')].map((one) => one.getAttribute('title'))

describe('the chats', () => {
  it('shows them in the order it is given, the window’s: a pinned chat stays where it is put', () => {
    const order: ChatListItem[] = [
      { id: 'b', title: 'Second, pinned', when: 'Mon', pinned: true },
      { id: 'a', title: 'First', when: 'just now' },
      { id: 'c', title: 'Third, pinned', when: '9 Dec', pinned: true },
    ]
    render(<ChatList chats={order} onOpen={vi.fn()} />)
    expect(titles(list())).toEqual(['Second, pinned', 'First', 'Third, pinned'])
  })

  it('reads each chat’s title with how it stands, and when it was last said to', () => {
    render(<ChatList chats={CHATS} onOpen={vi.fn()} />)
    const rows = within(list())
    expect(rows.getByRole('button', { name: 'What’s on port 6196, pinned, Mon' })).toBeInTheDocument()
    expect(rows.getByRole('button', { name: 'Free up space on this Mac, at work' })).toBeInTheDocument()
    expect(rows.getByRole('button', { name: 'Why is my Mac slow, needs you' })).toBeInTheDocument()
    expect(rows.getByRole('button', { name: 'Merge the scans into one PDF, 9 Dec' })).toBeInTheDocument()
  })

  it('opens a chat, and chooses the row of the one open', () => {
    const onOpen = vi.fn()
    render(<ChatList chats={CHATS} open="c-crdt" onOpen={onOpen} />)
    const open = screen.getByRole('button', { name: /^How CRDTs work/ })
    expect(open).toHaveAttribute('aria-current', 'true')
    expect(screen.getAllByRole('button').filter((one) => one.getAttribute('aria-current') === 'true')).toHaveLength(1)
    fireEvent.click(screen.getByRole('button', { name: /^Merge the scans/ }))
    expect(onOpen).toHaveBeenCalledWith('c-scans')
  })

  it('pins a chat, takes a pin off, and puts one away, from its row', () => {
    const onPin = vi.fn()
    const onArchive = vi.fn()
    render(<ChatList chats={CHATS.slice(0, 2)} onOpen={vi.fn()} onPin={onPin} onArchive={onArchive} />)
    const [pinned, other] = within(list()).getAllByRole('listitem')
    fireEvent.click(within(pinned as HTMLElement).getByRole('button', { name: 'Unpin' }))
    expect(onPin).toHaveBeenLastCalledWith('c-ports', false)
    fireEvent.click(within(other as HTMLElement).getByRole('button', { name: 'Pin' }))
    expect(onPin).toHaveBeenLastCalledWith('c-space', true)
    fireEvent.click(within(other as HTMLElement).getByRole('button', { name: 'Archive' }))
    expect(onArchive).toHaveBeenCalledWith('c-space')
  })

  it('offers no Pin or Archive it can’t do, and reads a row it can’t open', () => {
    render(<ChatList chats={CHATS} />)
    expect(screen.queryByRole('button', { name: /^(Pin|Unpin|Archive)$/ })).toBeNull()
    expect(screen.queryByRole('button', { name: /^What’s on port 6196/ })).toBeNull()
    expect(screen.getByText('What’s on port 6196')).toBeInTheDocument()
  })

  it('starts a chat from the + beside its heading, only where it can', () => {
    const onNew = vi.fn()
    const { unmount } = render(<ChatList chats={CHATS} onNew={onNew} />)
    fireEvent.click(screen.getByRole('button', { name: 'New chat' }))
    expect(onNew).toHaveBeenCalled()
    unmount()
    render(<ChatList chats={CHATS} />)
    expect(screen.queryByRole('button', { name: 'New chat' })).toBeNull()
  })
})

describe('the chats put away', () => {
  it('fold into a line with how many, which opens to them; one opens from there, with nothing else to do to it', () => {
    const onOpen = vi.fn()
    render(<ChatList chats={CHATS} archived={CHATS_ARCHIVED} onOpen={onOpen} onPin={vi.fn()} onArchive={vi.fn()} />)
    const fold = screen.getByRole('button', { name: 'Archived 3' })
    expect(fold).toHaveAttribute('aria-expanded', 'false')
    fireEvent.click(fold)
    expect(fold).toHaveAttribute('aria-expanded', 'true')
    const lisbon = screen.getByRole('button', { name: /^Plan a weekend in Lisbon/ })
    fireEvent.click(lisbon)
    expect(onOpen).toHaveBeenCalledWith('c-lisbon')
    const row = lisbon.closest('li') as HTMLElement
    expect(within(row).queryByRole('button', { name: /^(Pin|Archive)$/ })).toBeNull()
  })

  it('are open already when the chat open is among them', () => {
    render(<ChatList chats={CHATS} archived={CHATS_ARCHIVED} open="c-regex" onOpen={vi.fn()} />)
    expect(screen.getByRole('button', { name: 'Archived 3' })).toHaveAttribute('aria-expanded', 'true')
  })

  it('say when a chat goes there by itself, under the list', () => {
    render(<ChatList chats={CHATS} />)
    expect(screen.getByText('A chat quiet for a week is archived.')).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: /^Archived/ })).toBeNull()
  })

  it('stand alone when nothing else is left', () => {
    render(<ChatList chats={[]} archived={CHATS_ARCHIVED} />)
    expect(screen.getByRole('button', { name: 'Archived 3' })).toBeInTheDocument()
    expect(screen.queryByText(/kept here/)).toBeNull()
  })
})

describe('no chats at all', () => {
  it('say what will be here and how it gets here, with the + still beside the heading', () => {
    render(<ChatList chats={[]} onNew={vi.fn()} />)
    expect(screen.getByText('Ask with no project picked, and the chat is kept here.')).toBeInTheDocument()
    expect(screen.queryByText('A chat quiet for a week is archived.')).toBeNull()
    expect(screen.getByRole('button', { name: 'New chat' })).toBeInTheDocument()
  })

  it('say it in the window’s words', () => {
    render(<ChatList chats={[]} text={{ title: 'On this Mac', empty: 'Nothing yet.' }} />)
    expect(screen.getByRole('region', { name: 'On this Mac' })).toHaveTextContent('Nothing yet.')
  })
})
