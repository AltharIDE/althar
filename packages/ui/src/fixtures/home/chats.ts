import type { ChatListItem } from '../../home/ChatList/ChatList'

/* The person's chats on this Mac, on no project, as the home's side lists them: pinned first, then the latest. */

export const CHATS: readonly ChatListItem[] = [
  { id: 'c-ports', title: 'What’s on port 6196', when: 'Mon', pinned: true },
  { id: 'c-space', title: 'Free up space on this Mac', when: 'just now', live: true },
  { id: 'c-slow', title: 'Why is my Mac slow', when: '12 min ago', waiting: true },
  {
    id: 'c-brew',
    title: 'Clean up old Homebrew versions and the casks I installed for one project and never opened again',
    when: '2 h ago',
  },
  { id: 'c-crdt', title: 'How CRDTs work, with a small example', when: 'Yesterday' },
  { id: 'c-scans', title: 'Merge the scans into one PDF', when: '9 Dec' },
]

/** Gone quiet for a week, and put away. */
export const CHATS_ARCHIVED: readonly ChatListItem[] = [
  { id: 'c-lisbon', title: 'Plan a weekend in Lisbon', when: '28 Nov' },
  { id: 'c-dotfiles', title: 'Set up a new machine’s dotfiles', when: '21 Nov' },
  { id: 'c-regex', title: 'A regex for UK postcodes', when: '14 Nov' },
]
