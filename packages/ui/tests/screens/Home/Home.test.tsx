import { fireEvent, render, screen, within } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'

import { FERROUS, HALYARD, KESTREL, PROJECT_LIST, RUNNING, SINCE } from '../../../src/fixtures/home/home'
import { QUIET_FOLD } from '../../../src/home/ProjectList/ProjectList'
import { type HomeNeed, type WorkspaceProject, type HomeProps, Home } from '../../../src/screens/Home/Home'

const need = (key: string, project: typeof KESTREL, words: string): HomeNeed => ({ key, project, line: <p>{words}</p> })

const ASK = <p>A place to ask</p>

const home = (props: Partial<HomeProps> = {}) =>
  render(
    <Home
      needs={[need('a', KESTREL, 'A call')]}
      running={RUNNING}
      since={SINCE}
      looked="3 h ago"
      projects={PROJECT_LIST}
      ask={ASK}
      {...props}
    />,
  )

/** Whether `first` comes before `then` in the page. */
const before = (first: Node, then: Node) => (first.compareDocumentPosition(then) & Node.DOCUMENT_POSITION_FOLLOWING) !== 0

describe('Home', () => {
  it('puts what needs you under the place to ask, under one heading, with Althar’s light at the foot', () => {
    const { container } = home({ needs: [need('a', KESTREL, 'A call'), need('b', HALYARD, 'Another')] })
    const heading = screen.getByRole('heading', { name: 'Needs you', level: 2 })
    expect(before(screen.getByText('A place to ask'), heading)).toBe(true)
    expect(before(heading, screen.getByText('Another'))).toBe(true)
    // The light is decoration, behind the page.
    expect(container.querySelector('[aria-hidden="true"] canvas')).not.toBeNull()
  })

  it('has nothing under the place to ask when nothing waits: the light and the place to ask are the rest', () => {
    const { container } = home({ needs: [] })
    expect(screen.getByText('A place to ask')).toBeInTheDocument()
    expect(screen.queryByRole('heading', { name: 'Needs you' })).toBeNull()
    expect(screen.queryByRole('button', { name: /since you looked/ })).toBeNull()
    expect(container.querySelector('[aria-hidden="true"] canvas')).not.toBeNull()
  })

  it('keeps a line just answered where it was, under its project', () => {
    home({ needs: [need('a', KESTREL, 'A call'), { ...need('b', HALYARD, 'Answered'), answered: true }] })
    expect(within(screen.getByRole('region', { name: 'Halyard' })).getByText('Answered')).toBeInTheDocument()
  })

  it('gathers the calls under the project each is from, in the order the first came', () => {
    home({ needs: [need('a', KESTREL, 'First'), need('b', HALYARD, 'Second'), need('c', KESTREL, 'Third')] })
    const groups = screen.getAllByRole('heading', { level: 3 }).map((heading) => heading.textContent)
    expect(groups).toEqual(['Kestrel', 'Halyard'])
    const kestrel = screen.getByRole('region', { name: 'Kestrel' })
    expect(
      within(kestrel)
        .getAllByText(/First|Third/)
        .map((line) => line.textContent),
    ).toEqual(['First', 'Third'])
    expect(within(kestrel).queryByText('Second')).toBeNull()
  })

  it('keeps the work in progress in the projects’ list, not in the middle', () => {
    home({ onOpenProject: vi.fn() })
    const projects = screen.getByRole('complementary', { name: 'Projects' })
    // Kestrel has two tasks in progress: its row says so, under its name.
    expect(within(projects).getByRole('button', { name: /^Kestrel.*2 tasks in progress/ })).toBeInTheDocument()
    expect(screen.queryByText('Repair token refresh on privilege change')).toBeNull()
  })

  it('opens a project from its row', () => {
    const onOpenProject = vi.fn()
    home({ onOpenProject })
    const projects = screen.getByRole('complementary', { name: 'Projects' })
    fireEvent.click(within(projects).getByRole('button', { name: /^Ferrous/ }))
    expect(onOpenProject).toHaveBeenCalledWith('ferrous')
  })

  it('says only what is off under a project’s name', () => {
    home()
    const projects = screen.getByRole('complementary', { name: 'Projects' })
    // Halyard has one held for a reset; Kestrel has nothing off.
    expect(within(projects).getByText('1 held for a reset')).toBeInTheDocument()
    expect(within(projects).getAllByText(/held|stopped/)).toHaveLength(1)
  })

  it('offers to start a new project only when it can', () => {
    const onNewProject = vi.fn()
    const { unmount } = home({ onNewProject })
    fireEvent.click(screen.getByRole('button', { name: /New project/ }))
    expect(onNewProject).toHaveBeenCalled()
    unmount()
    home()
    expect(screen.queryByRole('button', { name: /New project/ })).toBeNull()
  })

  it('folds what the loop did into one line under the calls, which opens to what it happened to', () => {
    const onOpenEvent = vi.fn()
    home({ onOpenEvent })
    const line = screen.getByRole('button', { name: '5 things since you looked, 3 h ago' })
    expect(before(screen.getByText('A call'), line)).toBe(true)
    expect(screen.queryByRole('button', { name: 'Pull request #1191 opened' })).toBeNull()
    fireEvent.click(line)
    fireEvent.click(screen.getByRole('button', { name: 'Pull request #1191 opened' }))
    expect(onOpenEvent).toHaveBeenCalledWith('s1')
  })

  it('folds the quiet projects away only once there are many', () => {
    const quiet = (i: number): WorkspaceProject => ({
      id: `q${i}`,
      project: { ...FERROUS, seed: `q${i}`, name: `Quiet ${i}` },
      yours: 0,
    })
    const { unmount } = home({ projects: [...PROJECT_LIST, quiet(1)], onOpenProject: vi.fn() })
    expect(screen.getByRole('button', { name: /^Quiet 1/ })).toBeInTheDocument()
    unmount()
    home({ projects: [...PROJECT_LIST, ...Array.from({ length: QUIET_FOLD }, (_, i) => quiet(i))], onOpenProject: vi.fn() })
    expect(screen.queryByRole('button', { name: /^Quiet 1/ })).toBeNull()
    fireEvent.click(screen.getByRole('button', { name: `${QUIET_FOLD + 1} quiet projects` }))
    expect(screen.getByRole('button', { name: /^Quiet 1/ })).toBeInTheDocument()
  })

  it('puts the chats under the projects, at the side', () => {
    home({ chats: <section aria-label="Chats">The chats</section> })
    const projects = screen.getByRole('complementary', { name: 'Projects' })
    const chats = screen.getByRole('region', { name: 'Chats' })
    expect(projects.parentElement).toBe(chats.parentElement)
    expect(before(projects, chats)).toBe(true)
    expect(screen.getByRole('main')).not.toContainElement(chats)
  })
})

describe('a chat open on the home', () => {
  const CHAT = (
    <div>
      <p>The chat</p>
      <textarea aria-label="Ask Althar" />
    </div>
  )

  it('takes the middle’s place under the way back home: no place to ask, no calls, no light; the side stays', () => {
    const onBack = vi.fn()
    const { container } = home({ open: CHAT, onBack, chats: <section aria-label="Chats" /> })
    expect(screen.getByText('The chat')).toBeInTheDocument()
    expect(screen.queryByText('A place to ask')).toBeNull()
    expect(screen.queryByRole('heading', { name: 'Needs you' })).toBeNull()
    expect(container.querySelector('canvas')).toBeNull()
    expect(screen.getByRole('complementary', { name: 'Projects' })).toBeInTheDocument()
    expect(screen.getByRole('region', { name: 'Chats' })).toBeInTheDocument()
    fireEvent.click(screen.getByRole('button', { name: 'Back to Home' }))
    expect(onBack).toHaveBeenCalledTimes(1)
  })

  it('goes back on Escape from within it, once nothing in it has taken the key', () => {
    const onBack = vi.fn()
    home({ open: CHAT, onBack })
    const field = screen.getByRole('textbox', { name: 'Ask Althar' })
    fireEvent.keyDown(field, { key: 'Enter' })
    expect(onBack).not.toHaveBeenCalled()
    fireEvent.keyDown(field, { key: 'Escape' })
    expect(onBack).toHaveBeenCalledTimes(1)
  })

  it('leaves Escape to what in the chat hears it first: a handler, a field that keeps its own, or something open over it', () => {
    const onBack = vi.fn()
    home({
      open: (
        <div>
          <textarea aria-label="Takes it" onKeyDown={(event) => event.preventDefault()} />
          <input aria-label="Keeps its own" data-own-escape="" />
        </div>
      ),
      onBack,
    })
    fireEvent.keyDown(screen.getByRole('textbox', { name: 'Takes it' }), { key: 'Escape' })
    fireEvent.keyDown(screen.getByRole('textbox', { name: 'Keeps its own' }), { key: 'Escape' })
    expect(onBack).not.toHaveBeenCalled()
    const over = document.createElement('div')
    over.setAttribute('role', 'dialog')
    document.body.append(over)
    fireEvent.keyDown(screen.getByRole('textbox', { name: 'Keeps its own' }).parentElement as HTMLElement, { key: 'Escape' })
    over.remove()
    expect(onBack).not.toHaveBeenCalled()
  })

  it('draws no way back it can’t take, and Escape does nothing', () => {
    home({ open: CHAT })
    expect(screen.queryByRole('button', { name: 'Back to Home' })).toBeNull()
    expect(fireEvent.keyDown(screen.getByRole('textbox', { name: 'Ask Althar' }), { key: 'Escape' })).toBe(true)
  })

  it('names the way back in the window’s words', () => {
    home({ open: CHAT, onBack: vi.fn(), text: { back: 'Your home' } })
    expect(screen.getByRole('button', { name: 'Back to Your home' })).toBeInTheDocument()
  })
})
